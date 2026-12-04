use crate::terrain::{Perlin2D, WATER_LEVEL, WORLD_HALF_SIZE, WORLD_SEED, terrain_height};
use bevy::{
    camera::primitives::{Frustum, Sphere},
    math::Vec3A,
    prelude::*,
};
use std::collections::HashMap;

pub const CHUNK_SIZE: f32 = 20.0;
const CHUNK_GRID_HALF: i32 = (WORLD_HALF_SIZE / CHUNK_SIZE) as i32; // -5..5 -> 10x10 chunks

const GRASS_MODELS: &[&str] = &[
    "models/grasses/pasto_01_brote_tierno.glb",
    "models/grasses/pasto_02_mata_pradera.glb",
    "models/grasses/pasto_03_trebol_esmeralda.glb",
    "models/grasses/pasto_04_pasto_cinta.glb",
    "models/grasses/pasto_05_espiguilla_dorada.glb",
    "models/grasses/pasto_06_hierba_rocio.glb",
    "models/grasses/pasto_07_cola_de_zorro.glb",
    "models/grasses/pasto_08_helecho_enano.glb",
    "models/grasses/pasto_09_junco_fino.glb",
    "models/grasses/pasto_10_mata_silvestre.glb",
];

const ROCK_MODELS: &[&str] = &[
    "models/rocks/piedra_01_guijarro_tibio.glb",
    "models/rocks/piedra_02_trio_cantos.glb",
    "models/rocks/piedra_03_laja_sendero.glb",
    "models/rocks/piedra_04_canto_musgoso.glb",
    "models/rocks/piedra_05_roca_cuarzo_rosa.glb",
    "models/rocks/piedra_06_bloque_pizarra.glb",
    "models/rocks/piedra_07_pilar_basalto.glb",
    "models/rocks/piedra_08_penasco_musgo.glb",
    "models/rocks/piedra_09_cresta_mineral.glb",
    "models/rocks/piedra_10_roca_maestra.glb",
];

#[derive(Resource)]
pub struct WorldPropsAssets {
    pub grasses: Vec<Handle<Scene>>,
    pub rocks: Vec<Handle<Scene>>,
}

#[derive(Resource, Default)]
pub struct LoadedChunks {
    pub active: HashMap<IVec2, Entity>,
}

#[derive(Component)]
pub struct WorldChunk;

/// Precarga los handles de pastos y piedras para evitar tirones al cargar chunks.
pub fn setup_chunk_assets(mut commands: Commands, asset_server: Res<AssetServer>) {
    let grasses = GRASS_MODELS
        .iter()
        .map(|path| asset_server.load(GltfAssetLabel::Scene(0).from_asset(*path)))
        .collect();

    let rocks = ROCK_MODELS
        .iter()
        .map(|path| asset_server.load(GltfAssetLabel::Scene(0).from_asset(*path)))
        .collect();

    commands.insert_resource(WorldPropsAssets { grasses, rocks });
    commands.insert_resource(LoadedChunks::default());
}

/// PRNG determinista local para cada chunk `(cx, cz)`.
struct ChunkRng(u64);

impl ChunkRng {
    fn from_chunk(cx: i32, cz: i32) -> Self {
        let mut s = (WORLD_SEED as u64)
            ^ ((cx as i64 as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15))
            ^ ((cz as i64 as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9));
        if s == 0 {
            s = 0x94D0_49BB_1331_11EB;
        }
        Self(s)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn next_f32(&mut self) -> f32 {
        ((self.next_u64() >> 40) as f32) / ((1u64 << 24) as f32)
    }

    fn range(&mut self, min: f32, max: f32) -> f32 {
        min + (max - min) * self.next_f32()
    }
}

/// Carga los chunks visibles dentro del frustum de la cámara y descarga los que salen de vista.
pub fn update_visible_chunks(
    mut commands: Commands,
    props: Res<WorldPropsAssets>,
    mut loaded: ResMut<LoadedChunks>,
    camera_query: Query<(&Frustum, &Transform), With<Camera3d>>,
) {
    let Ok((frustum, cam_transform)) = camera_query.single() else {
        return;
    };

    let spawn_radius = CHUNK_SIZE * 0.85;
    let despawn_radius = CHUNK_SIZE * 1.1; // Histéresis para evitar parpadeo en los bordes
    let max_render_dist_sq = 110.0_f32.powi(2);

    let perlin = Perlin2D::new(WORLD_SEED ^ 0x55AA_55AA);

    for cz in -CHUNK_GRID_HALF..CHUNK_GRID_HALF {
        for cx in -CHUNK_GRID_HALF..CHUNK_GRID_HALF {
            let coord = IVec2::new(cx, cz);
            let center_x = (cx as f32 + 0.5) * CHUNK_SIZE;
            let center_z = (cz as f32 + 0.5) * CHUNK_SIZE;
            let center_y = terrain_height(center_x, center_z);
            let center = Vec3::new(center_x, center_y, center_z);

            let dist_sq = cam_transform.translation.distance_squared(center);
            let is_loaded = loaded.active.contains_key(&coord);

            if is_loaded {
                let keep = dist_sq <= max_render_dist_sq * 1.15
                    && frustum.intersects_sphere(
                        &Sphere {
                            center: Vec3A::from(center),
                            radius: despawn_radius,
                        },
                        true,
                    );
                if !keep {
                    if let Some(entity) = loaded.active.remove(&coord) {
                        commands.entity(entity).despawn();
                    }
                }
            } else {
                let should_spawn = dist_sq <= max_render_dist_sq
                    && frustum.intersects_sphere(
                        &Sphere {
                            center: Vec3A::from(center),
                            radius: spawn_radius,
                        },
                        true,
                    );
                if should_spawn {
                    let entity = spawn_chunk(&mut commands, &props, &perlin, cx, cz);
                    loaded.active.insert(coord, entity);
                }
            }
        }
    }
}

fn spawn_chunk(
    commands: &mut Commands,
    props: &WorldPropsAssets,
    perlin: &Perlin2D,
    cx: i32,
    cz: i32,
) -> Entity {
    let mut rng = ChunkRng::from_chunk(cx, cz);
    let base_x = cx as f32 * CHUNK_SIZE;
    let base_z = cz as f32 * CHUNK_SIZE;

    commands
        .spawn((WorldChunk, Transform::default(), Visibility::default()))
        .with_children(|parent| {
            // Pastos distribuidos según densidad determinista
            let grass_attempts = 26;
            for _ in 0..grass_attempts {
                let x = base_x + rng.range(0.5, CHUNK_SIZE - 0.5);
                let z = base_z + rng.range(0.5, CHUNK_SIZE - 0.5);
                let y = terrain_height(x, z);

                // Solo en tierra firme por encima del agua
                if y <= WATER_LEVEL + 0.12 {
                    continue;
                }

                // Ruido para formar parches naturales de pasto y claros
                let density = perlin.sample(x * 0.08, z * 0.08);
                if density < -0.15 {
                    continue;
                }

                let idx = (rng.next_u64() as usize) % props.grasses.len();
                let yaw = rng.range(0.0, std::f32::consts::TAU);
                let scale = rng.range(0.8, 1.3);

                parent.spawn((
                    SceneRoot(props.grasses[idx].clone()),
                    Transform::from_xyz(x, y, z)
                        .with_rotation(Quat::from_rotation_y(yaw))
                        .with_scale(Vec3::splat(scale)),
                ));
            }

            // Piedras distribuidas por el terreno y orillas
            let rock_attempts = 5;
            for _ in 0..rock_attempts {
                let x = base_x + rng.range(1.0, CHUNK_SIZE - 1.0);
                let z = base_z + rng.range(1.0, CHUNK_SIZE - 1.0);
                let y = terrain_height(x, z);

                if y <= WATER_LEVEL - 0.18 {
                    continue;
                }

                // Menos piedras que pasto
                if rng.next_f32() > 0.65 {
                    continue;
                }

                let idx = (rng.next_u64() as usize) % props.rocks.len();
                let yaw = rng.range(0.0, std::f32::consts::TAU);
                let scale = rng.range(0.75, 1.35);

                parent.spawn((
                    SceneRoot(props.rocks[idx].clone()),
                    Transform::from_xyz(x, y, z)
                        .with_rotation(Quat::from_rotation_y(yaw))
                        .with_scale(Vec3::splat(scale)),
                ));
            }
        })
        .id()
}
