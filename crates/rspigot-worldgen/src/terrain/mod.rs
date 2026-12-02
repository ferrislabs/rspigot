mod aquifer;
pub(crate) mod beardifier;
mod eval;
mod graph;

use rspigot_data::multi_noise::ClimateVariant;
use serde_json::Value;

use crate::climate::{Positional, Xoroshiro};
use crate::datapack::{block_state, worldgen};
pub(crate) use aquifer::Fluid;
use aquifer::{Aquifer, AquiferIds};
use eval::{Compiled, Sampler, lerp};
use graph::{Compiler, Id, Node};
use rspigot_domain::BlockStateId;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Cell {
    Default,
    Air,
    Water,
    Lava,
}

#[derive(Debug, Clone)]
pub(crate) struct Terrain {
    compiled: Compiled,
    final_density: Id,
    chunk_surface_input: Id,
    ids: AquiferIds,
    aquifer_random: Positional,
    ore_random: Positional,
    veins: Vec<Vein>,
    sea_level: i32,
    min_y: i32,
    height: i32,
}

pub(crate) struct Carving {
    aquifer: Aquifer,
}

impl Carving {
    pub(crate) fn substance(
        &mut self,
        sampler: &mut Sampler<'_>,
        x: i32,
        y: i32,
        z: i32,
    ) -> Option<Fluid> {
        self.aquifer.substance(sampler, x, y, z, 0.0)
    }
}

#[derive(Debug, Clone)]
struct Vein {
    ore: BlockStateId,
    raw: BlockStateId,
    filler: BlockStateId,
    raw_chance: f32,
    density: Id,
    richness: Id,
    filler_gap: Id,
}

pub(crate) fn variant_key(variant: ClimateVariant) -> &'static str {
    match variant {
        ClimateVariant::Normal => "normal",
        ClimateVariant::LargeBiomes => "large_biomes",
        ClimateVariant::Amplified => "amplified",
    }
}

pub(crate) fn climate_of(key: &str) -> ClimateVariant {
    match key {
        "normal" => ClimateVariant::Normal,
        "large_biomes" => ClimateVariant::LargeBiomes,
        "amplified" => ClimateVariant::Amplified,
        other => {
            let router = worldgen()["terrain"]["variants"][other]["router"].to_string();
            if router.contains("overworld_large_biomes/") {
                ClimateVariant::LargeBiomes
            } else if router.contains("overworld_amplified/") {
                ClimateVariant::Amplified
            } else {
                ClimateVariant::Normal
            }
        }
    }
}

pub(crate) fn surface_rule_of(key: &str) -> Option<&'static Value> {
    worldgen()["terrain"]["variants"][key].get("surface_rule")
}

pub(crate) fn check_function(functions: &Value, noises: &Value, name: &str) -> Result<(), String> {
    let mut compiler = Compiler::new(functions);
    compiler
        .build(&Value::String(name.to_owned()))
        .map_err(|error| format!("density function {name}: {error}"))?;
    missing_noise(noises, &compiler.finish(), name)
}

pub(crate) fn check_settings(
    functions: &Value,
    noises: &Value,
    settings: &Value,
) -> Result<(), String> {
    let mut compiler = Compiler::new(functions);
    let router = &settings["router"];
    let aquifers = &settings["aquifers"];
    let roots = [
        ("final_density", &router["final_density"]),
        ("chunk_surface_level", &router["chunk_surface_level"]),
        ("barrier", &aquifers["barrier"]),
        (
            "fluid_level_floodedness",
            &aquifers["fluid_level_floodedness"],
        ),
        ("fluid_level_spread", &aquifers["fluid_level_spread"]),
        ("lava", &aquifers["lava"]),
        ("exclusion", &aquifers["exclusion"]),
        ("surface_level", &aquifers["surface_level"]),
    ];
    for (label, root) in roots {
        compiler
            .build(root)
            .map_err(|error| format!("noise settings {label}: {error}"))?;
    }
    missing_noise(noises, &compiler.finish(), "noise settings")
}

fn missing_noise(noises: &Value, graph: &graph::Graph, owner: &str) -> Result<(), String> {
    match graph
        .noise_names
        .iter()
        .find(|name| noises.get(name.as_str()).is_none())
    {
        Some(name) => Err(format!("{owner} uses the unknown noise {name}")),
        None => Ok(()),
    }
}

impl Terrain {
    #[cfg(test)]
    pub(crate) fn new(seed: i64, variant: ClimateVariant) -> Self {
        Self::with_key(seed, variant_key(variant))
    }

    pub(crate) fn with_key(seed: i64, key: &str) -> Self {
        let data = &worldgen()["terrain"];
        let settings = &data["variants"][key];
        let mut compiler = Compiler::new(&data["functions"]);
        let build = |compiler: &mut Compiler<'_>, value: &Value| {
            compiler
                .build(value)
                .unwrap_or_else(|error| panic!("terrain data: {error}"))
        };
        let router = &settings["router"];
        let final_density = build(&mut compiler, &router["final_density"]);
        let chunk_surface = build(&mut compiler, &router["chunk_surface_level"]);
        let aquifers = &settings["aquifers"];
        let ids = AquiferIds {
            barrier: build(&mut compiler, &aquifers["barrier"]),
            floodedness: build(&mut compiler, &aquifers["fluid_level_floodedness"]),
            spread: build(&mut compiler, &aquifers["fluid_level_spread"]),
            lava: build(&mut compiler, &aquifers["lava"]),
            exclusion: build(&mut compiler, &aquifers["exclusion"]),
            surface_level: build(&mut compiler, &aquifers["surface_level"]),
        };
        let mut veins = Vec::new();
        for vein in settings["ore_veins"].as_array().into_iter().flatten() {
            let state = |key: &str| {
                block_state(&vein[key]).unwrap_or_else(|| panic!("ore vein block {key}"))
            };
            veins.push(Vein {
                ore: state("ore_block"),
                raw: state("raw_ore_block"),
                filler: state("filler_block"),
                raw_chance: vein["raw_ore_chance"].as_f64().unwrap_or(0.02) as f32,
                density: build(&mut compiler, &vein["density"]),
                richness: build(&mut compiler, &vein["richness"]),
                filler_gap: build(&mut compiler, &vein["filler_gap"]),
            });
        }
        let graph = compiler.finish();
        let chunk_surface_input = match graph.nodes[chunk_surface as usize] {
            Node::Interpolated { input, .. } => input,
            _ => chunk_surface,
        };
        let mut roots = vec![
            final_density,
            chunk_surface_input,
            ids.barrier,
            ids.floodedness,
            ids.spread,
            ids.lava,
            ids.exclusion,
            ids.surface_level,
        ];
        for vein in &veins {
            roots.extend([vein.density, vein.richness, vein.filler_gap]);
        }
        let compiled = Compiled::new(graph, seed, &roots);
        let aquifer_random = Xoroshiro::from_seed(seed)
            .fork_positional()
            .named("minecraft:aquifer")
            .fork_positional();
        let ore_random = Xoroshiro::from_seed(seed)
            .fork_positional()
            .named("minecraft:ore")
            .fork_positional();
        Self {
            compiled,
            final_density,
            chunk_surface_input,
            ids,
            aquifer_random,
            ore_random,
            veins,
            sea_level: settings["sea_level"].as_i64().unwrap_or(63) as i32,
            min_y: settings["min_y"].as_i64().unwrap_or(-64) as i32,
            height: settings["height"].as_i64().unwrap_or(384) as i32,
        }
    }

    pub(crate) fn sampler(&self) -> Sampler<'_> {
        Sampler::new(&self.compiled)
    }

    pub(crate) fn min_y(&self) -> i32 {
        self.min_y
    }

    pub(crate) fn depth(&self) -> i32 {
        self.height
    }

    pub(crate) fn carving(&self, sampler: &mut Sampler<'_>, x0: i32, z0: i32) -> Carving {
        Carving {
            aquifer: Aquifer::new(
                sampler,
                self.ids,
                self.aquifer_random,
                self.sea_level,
                x0,
                z0,
                self.min_y,
                self.height,
            ),
        }
    }

    pub(crate) fn fill(&self, sampler: &mut Sampler<'_>, x0: i32, z0: i32) -> Vec<Cell> {
        sampler.begin_chunk(x0, z0, self.min_y, self.height);
        let mut aquifer = Aquifer::new(
            sampler,
            self.ids,
            self.aquifer_random,
            self.sea_level,
            x0,
            z0,
            self.min_y,
            self.height,
        );
        let mut cells = vec![Cell::Default; (16 * 16 * self.height) as usize];
        for z in 0..16 {
            for x in 0..16 {
                for yy in (0..self.height).rev() {
                    let y = self.min_y + yy;
                    let density = sampler.eval(self.final_density, x0 + x, y, z0 + z);
                    let cell =
                        match aquifer.substance(sampler, x0 + x, y, z0 + z, f64::from(density)) {
                            None => Cell::Default,
                            Some(Fluid::Air) => Cell::Air,
                            Some(Fluid::Water) => Cell::Water,
                            Some(Fluid::Lava) => Cell::Lava,
                        };
                    cells[((yy * 16 + z) * 16 + x) as usize] = cell;
                }
            }
        }
        cells
    }

    pub(crate) fn surface_and_floor(
        &self,
        sampler: &mut Sampler<'_>,
        x: i32,
        z: i32,
    ) -> (i32, i32) {
        let (x0, z0) = (x & !15, z & !15);
        sampler.begin_chunk(x0, z0, self.min_y, self.height);
        let mut aquifer = Aquifer::new(
            sampler,
            self.ids,
            self.aquifer_random,
            self.sea_level,
            x0,
            z0,
            self.min_y,
            self.height,
        );
        let mut surface = None;
        for yy in (0..self.height).rev() {
            let y = self.min_y + yy;
            let density = sampler.eval(self.final_density, x, y, z);
            match aquifer.substance(sampler, x, y, z, f64::from(density)) {
                Some(Fluid::Air) => {}
                Some(Fluid::Water | Fluid::Lava) => {
                    surface.get_or_insert(y + 1);
                }
                None => return (surface.unwrap_or(y + 1), y + 1),
            }
        }
        (surface.unwrap_or(self.min_y), self.min_y)
    }

    pub(crate) fn chunk_surface_levels(
        &self,
        sampler: &mut Sampler<'_>,
        x0: i32,
        z0: i32,
    ) -> [f32; 256] {
        let mut corner =
            |dx: i32, dz: i32| sampler.eval(self.chunk_surface_input, x0 + dx, 0, z0 + dz);
        let (c00, c10, c01, c11) = (corner(0, 0), corner(16, 0), corner(0, 16), corner(16, 16));
        let inv = 1.0f32 / 16.0;
        std::array::from_fn(|i| {
            let (x, z) = ((i & 15) as f32, (i >> 4) as f32);
            let tz = z * inv;
            let a = lerp(tz, c00, c01);
            let b = lerp(tz, c10, c11);
            lerp(x * inv, a, b)
        })
    }

    pub(crate) fn vein(
        &self,
        sampler: &mut Sampler<'_>,
        x: i32,
        y: i32,
        z: i32,
    ) -> Option<BlockStateId> {
        for vein in &self.veins {
            let density = sampler.eval(vein.density, x, y, z);
            if density <= 0.0 {
                continue;
            }
            let mut random = self.ore_random.at(x, y, z);
            if density < random.next_float() {
                continue;
            }
            let richness = sampler.eval(vein.richness, x, y, z);
            if random.next_float() < richness && sampler.eval(vein.filler_gap, x, y, z) < 0.0 {
                return Some(if vein.raw_chance <= random.next_float() {
                    vein.ore
                } else {
                    vein.raw
                });
            }
            return Some(vein.filler);
        }
        None
    }

    pub(crate) fn column(&self, x: i32, z: i32) -> Vec<Cell> {
        let mut sampler = self.sampler();
        let cells = self.fill(&mut sampler, x & !15, z & !15);
        let (lx, lz) = ((x & 15) as usize, (z & 15) as usize);
        (0..self.height as usize)
            .map(|yy| cells[(yy * 16 + lz) * 16 + lx])
            .collect()
    }
}

#[cfg(test)]
mod tests;
