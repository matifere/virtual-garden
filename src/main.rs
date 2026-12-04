mod chunks;
mod terrain;

use bevy::{
    input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll},
    prelude::*,
    window::PrimaryWindow,
};
use chunks::{setup_chunk_assets, update_visible_chunks};
use std::f32::consts::FRAC_PI_4;
use terrain::{
    WATER_LEVEL, WORLD_HALF_SIZE, WORLD_SIZE, build_terrain_mesh, raycast_terrain, terrain_height,
};

const PLANT_MODELS: &[&str] = &[
    "models/plants/planta_01_dedos_de_jade.glb",
    "models/plants/planta_02_pompones_de_rocio.glb",
    "models/plants/planta_03_campanitas_de_coral.glb",
    "models/plants/planta_04_torre_de_amatista.glb",
    "models/plants/planta_05_arbol_de_ambar.glb",
    "models/plants/planta_06_palma_de_esmeralda.glb",
    "models/plants/planta_07_globos_de_zafiro.glb",
];

#[derive(Component)]
struct WaterSurface;

#[derive(Component)]
struct PlantGrowth {
    value: f32,
    speed: f32,
}

#[derive(Resource, Default)]
struct PlantIndex(usize);

#[derive(Component)]
struct OrbitCamera {
    focus: Vec3,
    yaw: f32,
    pitch: f32,
    distance: f32,
}

impl Default for OrbitCamera {
    fn default() -> Self {
        Self {
            focus: Vec3::new(0.0, terrain_height(0.0, 0.0).max(WATER_LEVEL), 0.0),
            yaw: FRAC_PI_4,
            pitch: 38.0_f32.to_radians(),
            distance: 18.0,
        }
    }
}

impl OrbitCamera {
    fn compute_transform(&self) -> Transform {
        let rotation = Quat::from_euler(EulerRot::YXZ, self.yaw, -self.pitch, 0.0);
        let offset = rotation * Vec3::Z * self.distance;
        Transform::from_translation(self.focus + offset).looking_at(self.focus, Vec3::Y)
    }
}

fn main() {
    App::new()
        .add_plugins(DefaultPlugins)
        .insert_resource(ClearColor(Color::srgb(0.68, 0.85, 0.96)))
        .insert_resource(GlobalAmbientLight {
            color: Color::srgb(0.88, 0.95, 1.0),
            brightness: 450.0,
            ..default()
        })
        .init_resource::<PlantIndex>()
        .add_systems(Startup, (setup_world, setup_chunk_assets))
        .add_systems(
            Update,
            (
                control_orbit_camera,
                update_visible_chunks,
                animate_water,
                plant_on_click,
                tick_growth,
            ),
        )
        .add_systems(PostUpdate, apply_growth_to_morph_weights)
        .run();
}

fn setup_world(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let cam = OrbitCamera::default();

    // Cámara 3D en perspectiva
    commands.spawn((Camera3d::default(), cam.compute_transform(), cam));

    // Sol cálido
    commands.spawn((
        DirectionalLight {
            color: Color::srgb(1.0, 0.97, 0.90),
            illuminance: 9_000.0,
            shadows_enabled: true,
            ..default()
        },
        Transform::from_xyz(35.0, 60.0, 40.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));

    // Terreno amplio (200x200 m) con Perlin noise determinista
    commands.spawn((
        Mesh3d(meshes.add(build_terrain_mesh())),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::WHITE,
            perceptual_roughness: 0.92,
            ..default()
        })),
    ));

    // Agua para las zonas bajas del mapa
    commands.spawn((
        WaterSurface,
        Mesh3d(meshes.add(Plane3d::default().mesh().size(WORLD_SIZE, WORLD_SIZE))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgba(0.14, 0.52, 0.72, 0.78),
            alpha_mode: AlphaMode::Blend,
            perceptual_roughness: 0.12,
            reflectance: 0.6,
            ..default()
        })),
        Transform::from_xyz(0.0, WATER_LEVEL, 0.0),
    ));
}

fn control_orbit_camera(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse_buttons: Res<ButtonInput<MouseButton>>,
    mouse_motion: Res<AccumulatedMouseMotion>,
    mouse_scroll: Res<AccumulatedMouseScroll>,
    mut query: Query<(&mut OrbitCamera, &mut Transform)>,
) {
    let Ok((mut cam, mut transform)) = query.single_mut() else {
        return;
    };

    let dt = time.delta_secs();

    // 1. Rotación e inclinación (Q/E o arrastrar con botón derecho)
    if keys.pressed(KeyCode::KeyQ) {
        cam.yaw += 1.8 * dt;
    }
    if keys.pressed(KeyCode::KeyE) {
        cam.yaw -= 1.8 * dt;
    }
    if mouse_buttons.pressed(MouseButton::Right) && mouse_motion.delta != Vec2::ZERO {
        cam.yaw -= mouse_motion.delta.x * 0.006;
        cam.pitch = (cam.pitch + mouse_motion.delta.y * 0.005)
            .clamp(12.0_f32.to_radians(), 80.0_f32.to_radians());
    }

    // 2. Dirección horizontal según el ángulo actual de la cámara
    let forward_xz = Vec3::new(-cam.yaw.sin(), 0.0, -cam.yaw.cos()).normalize();
    let right_xz = Vec3::new(cam.yaw.cos(), 0.0, -cam.yaw.sin()).normalize();

    // 3. Traslación por teclado (WASD o flechas; Shift para ir más rápido)
    let mut move_dir = Vec3::ZERO;
    if keys.pressed(KeyCode::KeyW) || keys.pressed(KeyCode::ArrowUp) {
        move_dir += forward_xz;
    }
    if keys.pressed(KeyCode::KeyS) || keys.pressed(KeyCode::ArrowDown) {
        move_dir -= forward_xz;
    }
    if keys.pressed(KeyCode::KeyD) || keys.pressed(KeyCode::ArrowRight) {
        move_dir += right_xz;
    }
    if keys.pressed(KeyCode::KeyA) || keys.pressed(KeyCode::ArrowLeft) {
        move_dir -= right_xz;
    }
    if move_dir != Vec3::ZERO {
        let boost = if keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight) {
            2.2
        } else {
            1.0
        };
        let pan_speed = 0.85 * cam.distance * boost;
        cam.focus += move_dir.normalize() * pan_speed * dt;
    }

    // 4. Traslación arrastrando con botón medio (rueda)
    if mouse_buttons.pressed(MouseButton::Middle) && mouse_motion.delta != Vec2::ZERO {
        let drag_speed = 0.0015 * cam.distance;
        cam.focus -= right_xz * mouse_motion.delta.x * drag_speed;
        cam.focus += forward_xz * mouse_motion.delta.y * drag_speed;
    }

    // Limitar el foco a los bordes del terreno y seguir suavemente la altura del suelo (o agua)
    cam.focus.x = cam.focus.x.clamp(-WORLD_HALF_SIZE, WORLD_HALF_SIZE);
    cam.focus.z = cam.focus.z.clamp(-WORLD_HALF_SIZE, WORLD_HALF_SIZE);
    let target_y = terrain_height(cam.focus.x, cam.focus.z).max(WATER_LEVEL);
    cam.focus.y += (target_y - cam.focus.y) * (12.0 * dt).min(1.0);

    // 5. Zoom acercando/alejando la distancia con la rueda del mouse
    if mouse_scroll.delta.y != 0.0 {
        let zoom_factor = 1.0 - mouse_scroll.delta.y * 0.1;
        cam.distance = (cam.distance * zoom_factor).clamp(2.5, 80.0);
    }

    *transform = cam.compute_transform();
}

fn animate_water(time: Res<Time>, mut query: Query<&mut Transform, With<WaterSurface>>) {
    for mut transform in &mut query {
        transform.translation.y = WATER_LEVEL + (time.elapsed_secs() * 1.1).sin() * 0.03;
    }
}

fn plant_on_click(
    mut commands: Commands,
    mouse_buttons: Res<ButtonInput<MouseButton>>,
    window_query: Query<&Window, With<PrimaryWindow>>,
    camera_query: Query<(&Camera, &GlobalTransform), With<OrbitCamera>>,
    asset_server: Res<AssetServer>,
    mut plant_index: ResMut<PlantIndex>,
) {
    if !mouse_buttons.just_pressed(MouseButton::Left) {
        return;
    }

    let Ok(window) = window_query.single() else {
        return;
    };
    let Some(cursor_pos) = window.cursor_position() else {
        return;
    };
    let Ok((camera, cam_transform)) = camera_query.single() else {
        return;
    };
    let Ok(ray) = camera.viewport_to_world(cam_transform, cursor_pos) else {
        return;
    };

    if let Some(hit) = raycast_terrain(ray) {
        // Solo plantar en tierra firme (por encima del agua)
        if hit.y <= WATER_LEVEL {
            return;
        }

        let model_path = PLANT_MODELS[plant_index.0 % PLANT_MODELS.len()];
        let yaw = (plant_index.0 as f32) * 1.37;
        plant_index.0 += 1;

        commands.spawn((
            SceneRoot(asset_server.load(GltfAssetLabel::Scene(0).from_asset(model_path))),
            Transform::from_translation(hit).with_rotation(Quat::from_rotation_y(yaw)),
            PlantGrowth {
                value: 0.0,
                speed: 0.25,
            },
        ));
    }
}

fn tick_growth(time: Res<Time>, mut query: Query<&mut PlantGrowth>) {
    for mut growth in &mut query {
        growth.value = (growth.value + growth.speed * time.delta_secs()).min(1.0);
    }
}

fn apply_growth_to_morph_weights(
    plants: Query<(Entity, &PlantGrowth)>,
    children_query: Query<&Children>,
    mut morph_query: Query<&mut MorphWeights>,
) {
    for (root_entity, growth) in &plants {
        let g = growth.value.clamp(0.0, 1.0);
        let w0 = (3.0 * g).min(2.0 - 3.0 * g).max(0.0);
        let w1 = (3.0 * g - 1.0).min(3.0 - 3.0 * g).max(0.0);
        let w2 = (3.0 * g - 2.0).clamp(0.0, 1.0);

        for descendant in children_query.iter_descendants(root_entity) {
            if let Ok(mut morph) = morph_query.get_mut(descendant) {
                let weights = morph.weights_mut();
                if weights.len() >= 3 {
                    weights[0] = w0;
                    weights[1] = w1;
                    weights[2] = w2;
                }
            }
        }
    }
}
