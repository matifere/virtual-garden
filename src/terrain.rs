use bevy::mesh::VertexAttributeValues;
use bevy::prelude::*;

pub const WORLD_SIZE: f32 = 200.0;
pub const WORLD_HALF_SIZE: f32 = WORLD_SIZE * 0.5;
pub const WORLD_SEED: u32 = 42_1337;
pub const WATER_LEVEL: f32 = -0.55;

/// Generador determinista de Perlin Noise 2D basado en una semilla fija.
pub struct Perlin2D {
    perm: [u8; 512],
}

impl Perlin2D {
    pub fn new(seed: u32) -> Self {
        let mut p = [0u8; 256];
        for (i, item) in p.iter_mut().enumerate() {
            *item = i as u8;
        }

        // Fisher-Yates determinista (xorshift32)
        let mut state = if seed == 0 { 0x9E37_79B9 } else { seed };
        for i in (1..256).rev() {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            let j = (state as usize) % (i + 1);
            p.swap(i, j);
        }

        let mut perm = [0u8; 512];
        for i in 0..512 {
            perm[i] = p[i & 255];
        }

        Self { perm }
    }

    #[inline]
    fn fade(t: f32) -> f32 {
        t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
    }

    #[inline]
    fn lerp(a: f32, b: f32, t: f32) -> f32 {
        a + t * (b - a)
    }

    #[inline]
    fn grad(hash: u8, x: f32, y: f32) -> f32 {
        match hash & 7 {
            0 => x + y,
            1 => -x + y,
            2 => x - y,
            3 => -x - y,
            4 => x,
            5 => -x,
            6 => y,
            _ => -y,
        }
    }

    /// Devuelve un valor aproximado en `[-1.0, 1.0]`.
    pub fn sample(&self, x: f32, y: f32) -> f32 {
        let xi = x.floor() as i32;
        let yi = y.floor() as i32;

        let xf = x - xi as f32;
        let yf = y - yi as f32;

        let x0 = (xi & 255) as usize;
        let y0 = (yi & 255) as usize;

        let u = Self::fade(xf);
        let v = Self::fade(yf);

        let aa = self.perm[self.perm[x0] as usize + y0];
        let ab = self.perm[self.perm[x0] as usize + y0 + 1];
        let ba = self.perm[self.perm[x0 + 1] as usize + y0];
        let bb = self.perm[self.perm[x0 + 1] as usize + y0 + 1];

        let x1 = Self::lerp(Self::grad(aa, xf, yf), Self::grad(ba, xf - 1.0, yf), u);
        let x2 = Self::lerp(
            Self::grad(ab, xf, yf - 1.0),
            Self::grad(bb, xf - 1.0, yf - 1.0),
            u,
        );

        Self::lerp(x1, x2, v)
    }

    /// Fractional Brownian Motion (varias octavas) para terreno natural.
    pub fn fbm(&self, x: f32, y: f32, octaves: u32, lacunarity: f32, gain: f32) -> f32 {
        let mut total = 0.0;
        let mut amplitude = 1.0;
        let mut frequency = 1.0;
        let mut max_amplitude = 0.0;

        for _ in 0..octaves {
            total += self.sample(x * frequency, y * frequency) * amplitude;
            max_amplitude += amplitude;
            amplitude *= gain;
            frequency *= lacunarity;
        }

        if max_amplitude > 0.0 {
            total / max_amplitude
        } else {
            0.0
        }
    }
}

/// Altura determinista del terreno en cualquier coordenada `(x, z)` del mundo.
pub fn terrain_height(x: f32, z: f32) -> f32 {
    let perlin = Perlin2D::new(WORLD_SEED);
    terrain_height_with(&perlin, x, z)
}

/// Calcula la intersección de un rayo 3D con la superficie del terreno.
pub fn raycast_terrain(ray: Ray3d) -> Option<Vec3> {
    let perlin = Perlin2D::new(WORLD_SEED);
    let max_dist = 250.0;
    let step = 0.5;

    let mut t_prev = 0.0;
    let mut t = 0.5;

    while t <= max_dist {
        let p = ray.get_point(t);
        let h = terrain_height_with(&perlin, p.x, p.z);

        if p.y <= h {
            // Refinar el punto exacto con búsqueda binaria
            let mut lo = t_prev;
            let mut hi = t;
            for _ in 0..8 {
                let mid = 0.5 * (lo + hi);
                let mp = ray.get_point(mid);
                if mp.y <= terrain_height_with(&perlin, mp.x, mp.z) {
                    hi = mid;
                } else {
                    lo = mid;
                }
            }

            let hit = ray.get_point(0.5 * (lo + hi));
            if hit.x.abs() <= WORLD_HALF_SIZE && hit.z.abs() <= WORLD_HALF_SIZE {
                return Some(Vec3::new(
                    hit.x,
                    terrain_height_with(&perlin, hit.x, hit.z),
                    hit.z,
                ));
            }
            return None;
        }

        t_prev = t;
        t += step;
    }

    None
}

fn terrain_height_with(perlin: &Perlin2D, x: f32, z: f32) -> f32 {
    let hills = perlin.fbm(x * 0.022, z * 0.022, 3, 2.0, 0.45) * 4.2;
    let detail = perlin.sample(x * 0.09 + 17.3, z * 0.09 - 9.1) * 0.35;
    hills + detail
}

/// Genera la malla del terreno de pasto con altura y variación de color deterministas.
pub fn build_terrain_mesh() -> Mesh {
    let perlin = Perlin2D::new(WORLD_SEED);
    let mut mesh = Plane3d::default()
        .mesh()
        .size(WORLD_SIZE, WORLD_SIZE)
        .subdivisions(199)
        .build();

    let mut colors: Vec<[f32; 4]> = Vec::new();

    if let Some(VertexAttributeValues::Float32x3(positions)) =
        mesh.attribute_mut(Mesh::ATTRIBUTE_POSITION)
    {
        colors.reserve(positions.len());

        let sand_color = LinearRgba::from(Color::srgb(0.62, 0.56, 0.38));
        let low_grass = LinearRgba::from(Color::srgb(0.22, 0.44, 0.17));
        let mid_grass = LinearRgba::from(Color::srgb(0.32, 0.56, 0.24));
        let high_grass = LinearRgba::from(Color::srgb(0.42, 0.64, 0.28));

        for pos in positions.iter_mut() {
            let h = terrain_height_with(&perlin, pos[0], pos[2]);
            pos[1] = h;

            // Variación sutil de color según altura y ruido local
            let patch = perlin.sample(pos[0] * 0.07 - 31.7, pos[2] * 0.07 + 12.4) * 0.12;
            let t = ((h + 3.0) / 6.0 + patch).clamp(0.0, 1.0);

            let grass = if t < 0.5 {
                let k = t * 2.0;
                [
                    low_grass.red + (mid_grass.red - low_grass.red) * k,
                    low_grass.green + (mid_grass.green - low_grass.green) * k,
                    low_grass.blue + (mid_grass.blue - low_grass.blue) * k,
                ]
            } else {
                let k = (t - 0.5) * 2.0;
                [
                    mid_grass.red + (high_grass.red - mid_grass.red) * k,
                    mid_grass.green + (high_grass.green - mid_grass.green) * k,
                    mid_grass.blue + (high_grass.blue - mid_grass.blue) * k,
                ]
            };

            // Transición a arena/tierra húmeda en las orillas y bajo el agua
            let shore_t = ((h - (WATER_LEVEL - 0.15)) / 0.45).clamp(0.0, 1.0);
            let c = [
                sand_color.red + (grass[0] - sand_color.red) * shore_t,
                sand_color.green + (grass[1] - sand_color.green) * shore_t,
                sand_color.blue + (grass[2] - sand_color.blue) * shore_t,
                1.0,
            ];

            colors.push(c);
        }
    }

    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    mesh.compute_normals();
    mesh
}
