use hyacinth_dsp::engines::{Engine, Patch};
use nih_plug::prelude::*;
#[derive(Params)]
pub struct KickControls {
    #[id = "kick_body"]
    pub body: FloatParam,
    #[id = "kick_beater"]
    pub beater: FloatParam,
    #[id = "kick_size"]
    pub size: FloatParam,
    #[id = "kick_tune"]
    pub tune: FloatParam,
    #[id = "kick_decay"]
    pub decay: FloatParam,
    #[id = "kick_damp"]
    pub damp: FloatParam,
    #[id = "kick_shape"]
    pub shape: FloatParam,
    #[id = "kick_low"]
    pub low: FloatParam,
    #[id = "kick_air"]
    pub air: FloatParam,
    #[id = "kick_depth"]
    pub depth: FloatParam,
    #[id = "kick_position"]
    pub position: FloatParam,
    #[id = "kick_hard"]
    pub hard: FloatParam,
    #[id = "kick_mass"]
    pub mass: FloatParam,
    #[id = "kick_force"]
    pub force: FloatParam,
    #[id = "kick_impact"]
    pub impact: FloatParam,
    #[id = "kick_drop"]
    pub drop: FloatParam,
    #[id = "kick_fall"]
    pub fall: FloatParam,
    #[id = "kick_tone"]
    pub tone: FloatParam,
    #[id = "kick_drive"]
    pub drive: FloatParam,
    #[id = "kick_level"]
    pub level: FloatParam,
    #[id = "kick_bpm"]
    pub bpm: FloatParam,
    #[id = "kick_choke"]
    pub choke: FloatParam,
    #[id = "kick_loop_on"]
    pub loop_on: FloatParam,
}
impl Default for KickControls {
    fn default() -> Self {
        Self {
            body: FloatParam::new(
                "Body",
                0.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 4.0 as f32,
                },
            )
            .with_step_size(1.),
            beater: FloatParam::new(
                "Beater",
                0.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 5.0 as f32,
                },
            )
            .with_step_size(1.),
            size: FloatParam::new(
                "Body size",
                1.0 as f32,
                FloatRange::Linear {
                    min: 0.6 as f32,
                    max: 1.8 as f32,
                },
            ),
            tune: FloatParam::new(
                "Fine tuning",
                0.0 as f32,
                FloatRange::Linear {
                    min: -12.0 as f32,
                    max: 12.0 as f32,
                },
            ),
            decay: FloatParam::new(
                "Bass decay",
                0.65 as f32,
                FloatRange::Linear {
                    min: 0.12 as f32,
                    max: 2.2 as f32,
                },
            ),
            damp: FloatParam::new(
                "Damping",
                0.65 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            shape: FloatParam::new(
                "Stiffness / shape",
                0.3 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            low: FloatParam::new(
                "Low weight",
                0.7 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            air: FloatParam::new(
                "Cavity",
                0.25 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            depth: FloatParam::new(
                "Cavity depth",
                0.6 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            position: FloatParam::new(
                "Strike position",
                0.18 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 0.9 as f32,
                },
            ),
            hard: FloatParam::new(
                "Hardness",
                0.45 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            mass: FloatParam::new(
                "Beater mass",
                0.55 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            force: FloatParam::new(
                "Strike force",
                0.85 as f32,
                FloatRange::Linear {
                    min: 0.25 as f32,
                    max: 1.0 as f32,
                },
            ),
            impact: FloatParam::new(
                "Impact",
                0.28 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            drop: FloatParam::new(
                "Pitch drop",
                16.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 36.0 as f32,
                },
            ),
            fall: FloatParam::new(
                "Drop time",
                0.035 as f32,
                FloatRange::Linear {
                    min: 0.008 as f32,
                    max: 0.18 as f32,
                },
            ),
            tone: FloatParam::new(
                "Brightness",
                0.73 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            drive: FloatParam::new(
                "Drive",
                0.12 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            level: FloatParam::new(
                "Output dB",
                -9.0 as f32,
                FloatRange::Linear {
                    min: -24.0 as f32,
                    max: 0.0 as f32,
                },
            ),
            bpm: FloatParam::new(
                "Tempo",
                120.0 as f32,
                FloatRange::Linear {
                    min: 40.0 as f32,
                    max: 240.0 as f32,
                },
            ),
            choke: FloatParam::new(
                "Cut previous tail",
                1.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            )
            .with_step_size(1.),
            loop_on: FloatParam::new(
                "Audition loop",
                0.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            )
            .with_step_size(1.),
        }
    }
}
impl KickControls {
    pub fn floats(&self) -> Vec<&FloatParam> {
        vec![
            &self.body,
            &self.beater,
            &self.size,
            &self.tune,
            &self.decay,
            &self.damp,
            &self.shape,
            &self.low,
            &self.air,
            &self.depth,
            &self.position,
            &self.hard,
            &self.mass,
            &self.force,
            &self.impact,
            &self.drop,
            &self.fall,
            &self.tone,
            &self.drive,
            &self.level,
            &self.bpm,
            &self.choke,
            &self.loop_on,
        ]
    }
}
#[derive(Params)]
pub struct ChainControls {
    #[id = "chain_dimension"]
    pub dimension: FloatParam,
    #[id = "chain_topology"]
    pub topology: FloatParam,
    #[id = "chain_mode"]
    pub mode: FloatParam,
    #[id = "chain_motion"]
    pub motion: FloatParam,
    #[id = "chain_coupling"]
    pub coupling: FloatParam,
    #[id = "chain_mixing"]
    pub mixing: FloatParam,
    #[id = "chain_brightness"]
    pub brightness: FloatParam,
    #[id = "chain_width"]
    pub width: FloatParam,
    #[id = "chain_attack"]
    pub attack: FloatParam,
    #[id = "chain_release"]
    pub release: FloatParam,
    #[id = "chain_space"]
    pub space: FloatParam,
    #[id = "chain_volume"]
    pub volume: FloatParam,
    #[id = "chain_freeze"]
    pub freeze: FloatParam,
}
impl Default for ChainControls {
    fn default() -> Self {
        Self {
            dimension: FloatParam::new(
                "Levels per qudit",
                3.0 as f32,
                FloatRange::Linear {
                    min: 2.0 as f32,
                    max: 4.0 as f32,
                },
            )
            .with_step_size(1.),
            topology: FloatParam::new(
                "Network",
                0.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 2.0 as f32,
                },
            )
            .with_step_size(1.),
            mode: FloatParam::new(
                "Readout",
                0.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 2.0 as f32,
                },
            )
            .with_step_size(1.),
            motion: FloatParam::new(
                "Motion",
                0.65 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 3.0 as f32,
                },
            ),
            coupling: FloatParam::new(
                "Link strength",
                0.8 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 2.5 as f32,
                },
            ),
            mixing: FloatParam::new(
                "Level mixing",
                0.75 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 2.5 as f32,
                },
            ),
            brightness: FloatParam::new(
                "Brightness",
                0.62 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            width: FloatParam::new(
                "Stereo width",
                0.65 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            attack: FloatParam::new(
                "Attack",
                0.035 as f32,
                FloatRange::Linear {
                    min: 0.008 as f32,
                    max: 1.5 as f32,
                },
            ),
            release: FloatParam::new(
                "Release",
                0.55 as f32,
                FloatRange::Linear {
                    min: 0.03 as f32,
                    max: 3.0 as f32,
                },
            ),
            space: FloatParam::new(
                "Echo",
                0.18 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 0.55 as f32,
                },
            ),
            volume: FloatParam::new(
                "Volume",
                0.45 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 0.65 as f32,
                },
            ),
            freeze: FloatParam::new(
                "Freeze",
                0.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            )
            .with_step_size(1.),
        }
    }
}
impl ChainControls {
    pub fn floats(&self) -> Vec<&FloatParam> {
        vec![
            &self.dimension,
            &self.topology,
            &self.mode,
            &self.motion,
            &self.coupling,
            &self.mixing,
            &self.brightness,
            &self.width,
            &self.attack,
            &self.release,
            &self.space,
            &self.volume,
            &self.freeze,
        ]
    }
}
#[derive(Params)]
pub struct AirtraceControls {
    #[id = "airtrace_tune"]
    pub tune: FloatParam,
    #[id = "airtrace_near"]
    pub near: FloatParam,
    #[id = "airtrace_pitch"]
    pub pitch: FloatParam,
    #[id = "airtrace_sweep"]
    pub sweep: FloatParam,
    #[id = "airtrace_hold"]
    pub hold: FloatParam,
    #[id = "airtrace_traffic"]
    pub traffic: FloatParam,
    #[id = "airtrace_level"]
    pub level: FloatParam,
    #[id = "airtrace_mode"]
    pub mode: FloatParam,
}
impl Default for AirtraceControls {
    fn default() -> Self {
        Self {
            tune: FloatParam::new(
                "Tuning",
                0.72 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            near: FloatParam::new(
                "Proximity",
                0.53 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            pitch: FloatParam::new(
                "Root note",
                0.32142857142857145 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            sweep: FloatParam::new(
                "Sweep rate",
                0.56 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            hold: FloatParam::new(
                "Peak decay",
                0.45 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            traffic: FloatParam::new(
                "Packet traffic",
                0.47 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            level: FloatParam::new(
                "Output",
                0.6 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            mode: FloatParam::new(
                "Readout",
                0.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 2.0 as f32,
                },
            )
            .with_step_size(1.),
        }
    }
}
impl AirtraceControls {
    pub fn floats(&self) -> Vec<&FloatParam> {
        vec![
            &self.tune,
            &self.near,
            &self.pitch,
            &self.sweep,
            &self.hold,
            &self.traffic,
            &self.level,
            &self.mode,
        ]
    }
}
#[derive(Params)]
pub struct EgressControls {
    #[id = "egress_speed"]
    pub speed: FloatParam,
    #[id = "egress_post"]
    pub post: FloatParam,
    #[id = "egress_x"]
    pub x: FloatParam,
    #[id = "egress_y"]
    pub y: FloatParam,
    #[id = "egress_pitch"]
    pub pitch: FloatParam,
    #[id = "egress_level"]
    pub level: FloatParam,
    #[id="egress_force"]
    pub force:FloatParam,
    #[id="egress_softbody"]
    pub softbody:FloatParam,
}
impl Default for EgressControls {
    fn default() -> Self {
        Self {
            force:FloatParam::new("Force",0.,FloatRange::Linear{min:0.,max:100.}),
            softbody:FloatParam::new("Softbody",0.,FloatRange::Linear{min:0.,max:1.}),
            speed: FloatParam::new(
                "Crowd speed",
                1.0 as f32,
                FloatRange::Linear {
                    min: 0.25 as f32,
                    max: 10.0 as f32,
                },
            ),
            post: FloatParam::new(
                "Post",
                1.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            )
            .with_step_size(1.),
            x: FloatParam::new(
                "Post X",
                0.56 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            y: FloatParam::new(
                "Post Y",
                0.13 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            pitch: FloatParam::new(
                "Pitch",
                48.0 as f32,
                FloatRange::Linear {
                    min: 36.0 as f32,
                    max: 72.0 as f32,
                },
            )
            .with_step_size(1.),
            level: FloatParam::new(
                "Level dB",
                -13.0 as f32,
                FloatRange::Linear {
                    min: -40.0 as f32,
                    max: -3.0 as f32,
                },
            ),
        }
    }
}
impl EgressControls {
    pub fn floats(&self) -> Vec<&FloatParam> {
        vec![
            &self.speed,
            &self.post,
            &self.x,
            &self.y,
            &self.pitch,
            &self.level,
            &self.force,
            &self.softbody,
        ]
    }
}
#[derive(Params)]
pub struct SnowControls {
    #[id = "snow_mode"]
    pub mode: FloatParam,
    #[id = "snow_angle"]
    pub angle: FloatParam,
    #[id = "snow_melt"]
    pub melt: FloatParam,
    #[id = "snow_attack"]
    pub attack: FloatParam,
    #[id = "snow_release"]
    pub release: FloatParam,
    #[id = "snow_space"]
    pub space: FloatParam,
    #[id = "snow_volume"]
    pub volume: FloatParam,
    #[id = "snow_motor"]
    pub motor: FloatParam,
    #[id = "snow_motor_rate"]
    pub motor_rate: FloatParam,
    #[id = "snow_random_voice"]
    pub random_voice: FloatParam,
    #[id="snow_free_motor"]
    pub free_motor:FloatParam,
}
impl Default for SnowControls {
    fn default() -> Self {
        Self {
            motor: FloatParam::new("Scan motor",0.,FloatRange::Linear{min:0.,max:1.}).with_step_size(1.),
            motor_rate: FloatParam::new("Motor speed (deg/s)",6.,FloatRange::Linear{min:-360.,max:360.}),
            free_motor:FloatParam::new("Free-running motor",0.,FloatRange::Linear{min:0.,max:1.}).with_step_size(1.),
            random_voice: FloatParam::new("New snowflake per voice",0.,FloatRange::Linear{min:0.,max:1.}).with_step_size(1.),
            mode: FloatParam::new(
                "Shape reading",
                0.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 2.0 as f32,
                },
            )
            .with_step_size(1.),
            angle: FloatParam::new(
                "Scan angle",
                17.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 30.0 as f32,
                },
            ),
            melt: FloatParam::new(
                "Melt",
                18.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 100.0 as f32,
                },
            ),
            attack: FloatParam::new(
                "Attack",
                0.02 as f32,
                FloatRange::Linear {
                    min: 0.005 as f32,
                    max: 1.5 as f32,
                },
            ),
            release: FloatParam::new(
                "Release",
                0.65 as f32,
                FloatRange::Linear {
                    min: 0.03 as f32,
                    max: 4.0 as f32,
                },
            ),
            space: FloatParam::new(
                "Legacy echo (unused)",
                18.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 100.0 as f32,
                },
            ).hide(),
            volume: FloatParam::new(
                "Volume",
                64.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 100.0 as f32,
                },
            ),
        }
    }
}
impl SnowControls {
    pub fn floats(&self) -> Vec<&FloatParam> {
        vec![
            &self.mode,
            &self.angle,
            &self.melt,
            &self.attack,
            &self.release,
            &self.space,
            &self.volume,
            &self.motor,
            &self.motor_rate,
            &self.random_voice,
            &self.free_motor,
        ]
    }
}
#[derive(Params)]
pub struct TubeControls {
    #[id = "tube_rate"]
    pub rate: FloatParam,
    #[id = "tube_heat"]
    pub heat: FloatParam,
    #[id = "tube_at"]
    pub at: FloatParam,
    #[id = "tube_lag"]
    pub lag: FloatParam,
    #[id = "tube_warm"]
    pub warm: FloatParam,
    #[id = "tube_loss"]
    pub loss: FloatParam,
    #[id = "tube_level"]
    pub level: FloatParam,
    #[id = "tube_heater"]
    pub heater: FloatParam,
    #[id = "tube_speed"]
    pub speed: FloatParam,
}
impl Default for TubeControls {
    fn default() -> Self {
        Self {
            rate: FloatParam::new(
                "Tube rate",
                140.0 as f32,
                FloatRange::Skewed {
                    min: 35.0 as f32,
                    max: 600.0 as f32,
                    factor: FloatRange::skew_factor(-2.),
                },
            ),
            heat: FloatParam::new(
                "Heater power",
                0.8 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.4 as f32,
                },
            ),
            at: FloatParam::new(
                "Heater position",
                0.24 as f32,
                FloatRange::Linear {
                    min: 0.08 as f32,
                    max: 0.92 as f32,
                },
            ),
            lag: FloatParam::new(
                "Heat-response lag",
                0.1 as f32,
                FloatRange::Skewed {
                    min: 0.02 as f32,
                    max: 0.4 as f32,
                    factor: FloatRange::skew_factor(-2.),
                },
            ),
            warm: FloatParam::new(
                "Warm / cool time",
                1.4 as f32,
                FloatRange::Skewed {
                    min: 0.25 as f32,
                    max: 8.0 as f32,
                    factor: FloatRange::skew_factor(-2.),
                },
            ),
            loss: FloatParam::new(
                "Acoustic loss",
                0.018 as f32,
                FloatRange::Skewed {
                    min: 0.006 as f32,
                    max: 0.06 as f32,
                    factor: FloatRange::skew_factor(-2.),
                },
            ),
            level: FloatParam::new(
                "Output",
                0.12 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 0.35 as f32,
                },
            ),
            heater: FloatParam::new(
                "Heater",
                1.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            )
            .with_step_size(1.),
            speed: FloatParam::new(
                "Playback speed",
                1.0 as f32,
                FloatRange::Skewed {
                    min: 0.00048828125 as f32,
                    max: 1.0 as f32,
                    factor: FloatRange::skew_factor(-2.),
                },
            ),
        }
    }
}
impl TubeControls {
    pub fn floats(&self) -> Vec<&FloatParam> {
        vec![
            &self.rate,
            &self.heat,
            &self.at,
            &self.lag,
            &self.warm,
            &self.loss,
            &self.level,
            &self.heater,
            &self.speed,
        ]
    }
}
#[derive(Params)]
pub struct ExcitableControls {
    #[id = "excitable_rate"]
    pub rate: FloatParam,
    #[id = "excitable_threshold"]
    pub threshold: FloatParam,
    #[id = "excitable_recovery"]
    pub recovery: FloatParam,
    #[id = "excitable_coupling"]
    pub coupling: FloatParam,
    #[id = "excitable_drive"]
    pub drive: FloatParam,
    #[id = "excitable_level"]
    pub level: FloatParam,
    #[id = "excitable_speed"]
    pub speed: FloatParam,
    #[id = "excitable_pattern"]
    pub pattern: FloatParam,
    #[id = "excitable_pickup"]
    pub pickup: FloatParam,
}
impl Default for ExcitableControls {
    fn default() -> Self {
        Self {
            rate: FloatParam::new(
                "Field rate",
                1000.0 as f32,
                FloatRange::Skewed {
                    min: 20.0 as f32,
                    max: 2400.0 as f32,
                    factor: FloatRange::skew_factor(-2.),
                },
            ),
            threshold: FloatParam::new(
                "Firing threshold",
                0.035 as f32,
                FloatRange::Linear {
                    min: 0.005 as f32,
                    max: 0.14 as f32,
                },
            ),
            recovery: FloatParam::new(
                "Recovery rate",
                0.8 as f32,
                FloatRange::Skewed {
                    min: 0.25 as f32,
                    max: 2.5 as f32,
                    factor: FloatRange::skew_factor(-2.),
                },
            ),
            coupling: FloatParam::new(
                "Neighbor coupling",
                1.8 as f32,
                FloatRange::Skewed {
                    min: 0.4 as f32,
                    max: 4.0 as f32,
                    factor: FloatRange::skew_factor(-2.),
                },
            ),
            drive: FloatParam::new(
                "DC drive",
                0.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            level: FloatParam::new(
                "Output",
                0.16 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 0.35 as f32,
                },
            ),
            speed: FloatParam::new(
                "Playback speed",
                1.0 as f32,
                FloatRange::Skewed {
                    min: 0.00048828125 as f32,
                    max: 1.0 as f32,
                    factor: FloatRange::skew_factor(-2.),
                },
            ),
            pattern: FloatParam::new(
                "Starting pattern",
                0.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 2.0 as f32,
                },
            )
            .with_step_size(1.),
            pickup: FloatParam::new(
                "Pickup",
                0.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 2.0 as f32,
                },
            )
            .with_step_size(1.),
        }
    }
}
impl ExcitableControls {
    pub fn floats(&self) -> Vec<&FloatParam> {
        vec![
            &self.rate,
            &self.threshold,
            &self.recovery,
            &self.coupling,
            &self.drive,
            &self.level,
            &self.speed,
            &self.pattern,
            &self.pickup,
        ]
    }
}
#[derive(Params)]
pub struct SolitonControls {
    #[id = "soliton_rate"]
    pub rate: FloatParam,
    #[id = "soliton_height"]
    pub height: FloatParam,
    #[id = "soliton_beta"]
    pub beta: FloatParam,
    #[id = "soliton_loss"]
    pub loss: FloatParam,
    #[id = "soliton_level"]
    pub level: FloatParam,
    #[id = "soliton_speed"]
    pub speed: FloatParam,
    #[id = "soliton_pattern"]
    pub pattern: FloatParam,
    #[id = "soliton_pickup"]
    pub pickup: FloatParam,
}
impl Default for SolitonControls {
    fn default() -> Self {
        Self {
            rate: FloatParam::new(
                "Travel rate",
                100.0 as f32,
                FloatRange::Skewed {
                    min: 5.0 as f32,
                    max: 600.0 as f32,
                    factor: FloatRange::skew_factor(-2.),
                },
            ),
            height: FloatParam::new(
                "Next pulse height",
                0.82 as f32,
                FloatRange::Linear {
                    min: 0.25 as f32,
                    max: 1.05 as f32,
                },
            ),
            beta: FloatParam::new(
                "Nonlinearity",
                1.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.8 as f32,
                },
            ),
            loss: FloatParam::new(
                "Loss",
                0.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            level: FloatParam::new(
                "Output",
                0.14 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 0.35 as f32,
                },
            ),
            speed: FloatParam::new(
                "Playback speed",
                1.0 as f32,
                FloatRange::Skewed {
                    min: 0.00048828125 as f32,
                    max: 1.0 as f32,
                    factor: FloatRange::skew_factor(-2.),
                },
            ),
            pattern: FloatParam::new(
                "Starting arrangement",
                1.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 2.0 as f32,
                },
            )
            .with_step_size(1.),
            pickup: FloatParam::new(
                "Pickup",
                0.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 2.0 as f32,
                },
            )
            .with_step_size(1.),
        }
    }
}
impl SolitonControls {
    pub fn floats(&self) -> Vec<&FloatParam> {
        vec![
            &self.rate,
            &self.height,
            &self.beta,
            &self.loss,
            &self.level,
            &self.speed,
            &self.pattern,
            &self.pickup,
        ]
    }
}
#[derive(Params)]
pub struct OmniControls {
    #[id = "omni_pulse"]
    pub pulse: FloatParam,
    #[id = "omni_body"]
    pub body: FloatParam,
    #[id = "omni_cutoff"]
    pub cutoff: FloatParam,
    #[id = "omni_resonance"]
    pub resonance: FloatParam,
    #[id = "omni_sub"]
    pub sub: FloatParam,
    #[id = "omni_attack"]
    pub attack: FloatParam,
    #[id = "omni_decay"]
    pub decay: FloatParam,
    #[id = "omni_sustain"]
    pub sustain: FloatParam,
    #[id = "omni_release"]
    pub release: FloatParam,
    #[id = "omni_volume"]
    pub volume: FloatParam,
}
impl Default for OmniControls {
    fn default() -> Self {
        Self {
            pulse: FloatParam::new(
                "Pulse width",
                0.5 as f32,
                FloatRange::Linear {
                    min: 0.1 as f32,
                    max: 0.5 as f32,
                },
            ),
            body: FloatParam::new(
                "Thriftshop body",
                1.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            cutoff: FloatParam::new(
                "Filter cutoff",
                16000.0 as f32,
                FloatRange::Skewed {
                    min: 80.0 as f32,
                    max: 16000.0 as f32,
                    factor: FloatRange::skew_factor(-2.),
                },
            ),
            resonance: FloatParam::new(
                "Resonance",
                0.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            sub: FloatParam::new(
                "Sub octave",
                0.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            attack: FloatParam::new(
                "Attack",
                0.01 as f32,
                FloatRange::Skewed {
                    min: 0.005 as f32,
                    max: 2.0 as f32,
                    factor: FloatRange::skew_factor(-2.),
                },
            ),
            decay: FloatParam::new(
                "Decay",
                0.15 as f32,
                FloatRange::Skewed {
                    min: 0.01 as f32,
                    max: 3.0 as f32,
                    factor: FloatRange::skew_factor(-2.),
                },
            ),
            sustain: FloatParam::new(
                "Sustain",
                1.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            release: FloatParam::new(
                "Release",
                0.18 as f32,
                FloatRange::Skewed {
                    min: 0.02 as f32,
                    max: 4.0 as f32,
                    factor: FloatRange::skew_factor(-2.),
                },
            ),
            volume: FloatParam::new(
                "Volume",
                0.7 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
        }
    }
}
impl OmniControls {
    pub fn floats(&self) -> Vec<&FloatParam> {
        vec![
            &self.pulse,
            &self.body,
            &self.cutoff,
            &self.resonance,
            &self.sub,
            &self.attack,
            &self.decay,
            &self.sustain,
            &self.release,
            &self.volume,
        ]
    }
}
#[derive(Params)]
pub struct PianoControls {
    #[id = "piano_hammer"]
    pub hammer: FloatParam,
    #[id = "piano_stiffness"]
    pub stiffness: FloatParam,
    #[id = "piano_coupling"]
    pub coupling: FloatParam,
    #[id = "piano_decay"]
    pub decay: FloatParam,
    #[id = "piano_memory"]
    pub memory: FloatParam,
    #[id = "piano_quantum"]
    pub quantum: FloatParam,
    #[id = "piano_room"]
    pub room: FloatParam,
    #[id = "piano_volume"]
    pub volume: FloatParam,
}
impl Default for PianoControls {
    fn default() -> Self {
        Self {
            hammer: FloatParam::new(
                "Hammer hardness",
                0.5 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            stiffness: FloatParam::new(
                "String stiffness",
                0.25 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            coupling: FloatParam::new(
                "Energy exchange",
                0.42 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            decay: FloatParam::new(
                "Ring time",
                0.54 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            memory: FloatParam::new(
                "Material memory",
                0.38 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            quantum: FloatParam::new(
                "Quantum scale",
                0.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            room: FloatParam::new(
                "Room",
                0.18 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            volume: FloatParam::new(
                "Volume",
                0.68 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
        }
    }
}
impl PianoControls {
    pub fn floats(&self) -> Vec<&FloatParam> {
        vec![
            &self.hammer,
            &self.stiffness,
            &self.coupling,
            &self.decay,
            &self.memory,
            &self.quantum,
            &self.room,
            &self.volume,
        ]
    }
}
#[derive(Params)]
pub struct EmberControls {
    #[id = "ember_heat"]
    pub heat: FloatParam,
    #[id = "ember_air"]
    pub air: FloatParam,
    #[id = "ember_water"]
    pub water: FloatParam,
    #[id = "ember_resin"]
    pub resin: FloatParam,
    #[id = "ember_strength"]
    pub strength: FloatParam,
    #[id = "ember_spread"]
    pub spread: FloatParam,
    #[id = "ember_evolution"]
    pub evolution: FloatParam,
    #[id = "ember_crackle"]
    pub crackle: FloatParam,
    #[id = "ember_hiss"]
    pub hiss: FloatParam,
    #[id = "ember_roar"]
    pub roar: FloatParam,
    #[id = "ember_body"]
    pub body: FloatParam,
    #[id = "ember_ring"]
    pub ring: FloatParam,
    #[id = "ember_tone"]
    pub tone: FloatParam,
    #[id = "ember_space"]
    pub space: FloatParam,
    #[id = "ember_level"]
    pub level: FloatParam,
    #[id = "ember_note"]
    pub note: FloatParam,
    #[id = "ember_material"]
    pub material: FloatParam,
    #[id = "ember_feed"]
    pub feed: FloatParam,
    #[id = "ember_drone"]
    pub drone: FloatParam,
    #[id = "ember_freeze"]
    pub freeze: FloatParam,
}
impl Default for EmberControls {
    fn default() -> Self {
        Self {
            heat: FloatParam::new(
                "Heat",
                0.62 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            air: FloatParam::new(
                "Air / oxygen",
                0.6 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            water: FloatParam::new(
                "Moisture",
                0.32 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            resin: FloatParam::new(
                "Volatiles",
                0.55 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            strength: FloatParam::new(
                "Strength",
                0.55 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            spread: FloatParam::new(
                "Heat spread",
                0.45 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            evolution: FloatParam::new(
                "Evolution",
                0.4 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            crackle: FloatParam::new(
                "Crackle",
                0.72 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            hiss: FloatParam::new(
                "Hiss",
                0.42 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            roar: FloatParam::new(
                "Roar",
                0.65 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            body: FloatParam::new(
                "Pitched body",
                0.3 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            ring: FloatParam::new(
                "Body decay",
                0.38 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            tone: FloatParam::new(
                "Brightness",
                0.65 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            space: FloatParam::new(
                "Space",
                0.22 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            level: FloatParam::new(
                "Output",
                0.55 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            note: FloatParam::new(
                "Note",
                48.0 as f32,
                FloatRange::Linear {
                    min: 24.0 as f32,
                    max: 84.0 as f32,
                },
            ),
            material: FloatParam::new(
                "Resonator",
                0.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 2.0 as f32,
                },
            )
            .with_step_size(1.),
            feed: FloatParam::new(
                "Auto-feed",
                1.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            )
            .with_step_size(1.),
            drone: FloatParam::new(
                "Drone",
                1.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            )
            .with_step_size(1.),
            freeze: FloatParam::new(
                "Freeze",
                0.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            )
            .with_step_size(1.),
        }
    }
}
impl EmberControls {
    pub fn floats(&self) -> Vec<&FloatParam> {
        vec![
            &self.heat,
            &self.air,
            &self.water,
            &self.resin,
            &self.strength,
            &self.spread,
            &self.evolution,
            &self.crackle,
            &self.hiss,
            &self.roar,
            &self.body,
            &self.ring,
            &self.tone,
            &self.space,
            &self.level,
            &self.note,
            &self.material,
            &self.feed,
            &self.drone,
            &self.freeze,
        ]
    }
}
#[derive(Params)]
pub struct LearningControls {
    #[id = "learning_pitch"]
    pub pitch: FloatParam,
    #[id = "learning_tension"]
    pub tension: FloatParam,
    #[id = "learning_momentum"]
    pub momentum: FloatParam,
    #[id = "learning_curiosity"]
    pub curiosity: FloatParam,
    #[id = "learning_color"]
    pub color: FloatParam,
    #[id = "learning_feedback"]
    pub feedback: FloatParam,
    #[id = "learning_speed"]
    pub speed: FloatParam,
    #[id = "learning_lag"]
    pub lag: FloatParam,
    #[id = "learning_mode"]
    pub mode: FloatParam,
    #[id = "learning_width"]
    pub width: FloatParam,
    #[id = "learning_detune"]
    pub detune: FloatParam,
    #[id = "learning_phase"]
    pub phase: FloatParam,
    #[id = "learning_level"]
    pub level: FloatParam,
    #[id = "learning_learn"]
    pub learn: FloatParam,
    #[id = "learning_explore"]
    pub explore: FloatParam,
    #[id = "learning_freeze"]
    pub freeze: FloatParam,
}
impl Default for LearningControls {
    fn default() -> Self {
        Self {
            pitch: FloatParam::new(
                "Frequency",
                440.0 as f32,
                FloatRange::Skewed {
                    min: 25.0 as f32,
                    max: 4000.0 as f32,
                    factor: FloatRange::skew_factor(-2.),
                },
            ),
            tension: FloatParam::new(
                "Tension",
                0.45 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            momentum: FloatParam::new(
                "Momentum",
                0.35 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            curiosity: FloatParam::new(
                "Curiosity",
                0.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            color: FloatParam::new(
                "Color coupling",
                0.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            feedback: FloatParam::new(
                "Self-listening",
                0.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            speed: FloatParam::new(
                "Training speed",
                1.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 16.0 as f32,
                },
            ),
            lag: FloatParam::new(
                "Initial reluctance",
                5.0 as f32,
                FloatRange::Linear {
                    min: 0.1 as f32,
                    max: 12.0 as f32,
                },
            ),
            mode: FloatParam::new(
                "Color transform",
                0.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 3.0 as f32,
                },
            )
            .with_step_size(1.),
            width: FloatParam::new(
                "Stereo divergence",
                0.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            detune: FloatParam::new(
                "L/R detune",
                0.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 35.0 as f32,
                },
            ),
            phase: FloatParam::new(
                "Right phase",
                0.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            level: FloatParam::new(
                "Output dB",
                -18.0 as f32,
                FloatRange::Linear {
                    min: -48.0 as f32,
                    max: -6.0 as f32,
                },
            ),
            learn: FloatParam::new(
                "Learning",
                1.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            )
            .with_step_size(1.),
            explore: FloatParam::new(
                "Explore",
                0.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            )
            .with_step_size(1.),
            freeze: FloatParam::new(
                "Freeze timbre",
                0.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            )
            .with_step_size(1.),
        }
    }
}
impl LearningControls {
    pub fn floats(&self) -> Vec<&FloatParam> {
        vec![
            &self.pitch,
            &self.tension,
            &self.momentum,
            &self.curiosity,
            &self.color,
            &self.feedback,
            &self.speed,
            &self.lag,
            &self.mode,
            &self.width,
            &self.detune,
            &self.phase,
            &self.level,
            &self.learn,
            &self.explore,
            &self.freeze,
        ]
    }
}
#[derive(Params)]
pub struct ContactControls {
    #[id = "contact_depth"]
    pub depth: FloatParam,
    #[id = "contact_pressure"]
    pub pressure: FloatParam,
    #[id = "contact_wear"]
    pub wear: FloatParam,
    #[id = "contact_voltage"]
    pub voltage: FloatParam,
    #[id = "contact_resonance"]
    pub resonance: FloatParam,
    #[id = "contact_motion"]
    pub motion: FloatParam,
    #[id = "contact_rate"]
    pub rate: FloatParam,
    #[id = "contact_tone"]
    pub tone: FloatParam,
    #[id = "contact_release"]
    pub release: FloatParam,
    #[id = "contact_space"]
    pub space: FloatParam,
    #[id = "contact_level"]
    pub level: FloatParam,
    #[id = "contact_material"]
    pub material: FloatParam,
    #[id = "contact_drone"]
    pub drone: FloatParam,
}
impl Default for ContactControls {
    fn default() -> Self {
        Self {
            depth: FloatParam::new(
                "Plug depth",
                0.72 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            pressure: FloatParam::new(
                "Pressure",
                0.62 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            wear: FloatParam::new(
                "Wear",
                0.28 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            voltage: FloatParam::new(
                "Voltage",
                0.56 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            resonance: FloatParam::new(
                "Resonance",
                0.48 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            motion: FloatParam::new(
                "Motion",
                0.08 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            rate: FloatParam::new(
                "Motion rate",
                0.33 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            tone: FloatParam::new(
                "Brightness",
                0.66 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            release: FloatParam::new(
                "Release",
                0.34 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            space: FloatParam::new(
                "Space",
                0.22 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            level: FloatParam::new(
                "Level",
                0.65 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            material: FloatParam::new(
                "Contact material",
                0.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 2.0 as f32,
                },
            )
            .with_step_size(1.),
            drone: FloatParam::new(
                "Drone",
                0.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            )
            .with_step_size(1.),
        }
    }
}
impl ContactControls {
    pub fn floats(&self) -> Vec<&FloatParam> {
        vec![
            &self.depth,
            &self.pressure,
            &self.wear,
            &self.voltage,
            &self.resonance,
            &self.motion,
            &self.rate,
            &self.tone,
            &self.release,
            &self.space,
            &self.level,
            &self.material,
            &self.drone,
        ]
    }
}
#[derive(Params)]
pub struct GardenControls {
    #[id = "garden_pitch"]
    pub pitch: FloatParam,
    #[id = "garden_spread"]
    pub spread: FloatParam,
    #[id = "garden_memory"]
    pub memory: FloatParam,
    #[id = "garden_coupling"]
    pub coupling: FloatParam,
    #[id = "garden_select"]
    pub select: FloatParam,
    #[id = "garden_color"]
    pub color: FloatParam,
    #[id = "garden_motion"]
    pub motion: FloatParam,
    #[id = "garden_width"]
    pub width: FloatParam,
    #[id = "garden_detune"]
    pub detune: FloatParam,
    #[id = "garden_phase"]
    pub phase: FloatParam,
    #[id = "garden_level"]
    pub level: FloatParam,
    #[id = "garden_drone"]
    pub drone: FloatParam,
    #[id = "garden_evolve"]
    pub evolve: FloatParam,
    #[id = "garden_mode"]
    pub mode: FloatParam,
}
impl Default for GardenControls {
    fn default() -> Self {
        Self {
            pitch: FloatParam::new(
                "Frequency",
                110.0 as f32,
                FloatRange::Skewed {
                    min: 25.0 as f32,
                    max: 2400.0 as f32,
                    factor: FloatRange::skew_factor(-2.),
                },
            ),
            spread: FloatParam::new(
                "Spread",
                0.42 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            memory: FloatParam::new(
                "Memory",
                0.6 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            coupling: FloatParam::new(
                "Exchange",
                0.24 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            select: FloatParam::new(
                "Selection",
                0.25 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            color: FloatParam::new(
                "Color",
                0.32 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            motion: FloatParam::new(
                "Motion",
                0.22 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            width: FloatParam::new(
                "Stereo",
                0.7 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            detune: FloatParam::new(
                "L/R detune",
                9.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 40.0 as f32,
                },
            ),
            phase: FloatParam::new(
                "Right phase",
                0.13 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            level: FloatParam::new(
                "Output dB",
                -18.0 as f32,
                FloatRange::Linear {
                    min: -48.0 as f32,
                    max: -6.0 as f32,
                },
            ),
            drone: FloatParam::new(
                "Drone",
                1.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            )
            .with_step_size(1.),
            evolve: FloatParam::new(
                "Evolve",
                1.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            )
            .with_step_size(1.),
            mode: FloatParam::new(
                "Color readout",
                0.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 3.0 as f32,
                },
            )
            .with_step_size(1.),
        }
    }
}
impl GardenControls {
    pub fn floats(&self) -> Vec<&FloatParam> {
        vec![
            &self.pitch,
            &self.spread,
            &self.memory,
            &self.coupling,
            &self.select,
            &self.color,
            &self.motion,
            &self.width,
            &self.detune,
            &self.phase,
            &self.level,
            &self.drone,
            &self.evolve,
            &self.mode,
        ]
    }
}
#[derive(Params)]
pub struct PrismControls {
    #[id = "prism_pitch"]
    pub pitch: FloatParam,
    #[id = "prism_context"]
    pub context: FloatParam,
    #[id = "prism_focus"]
    pub focus: FloatParam,
    #[id = "prism_depth"]
    pub depth: FloatParam,
    #[id = "prism_feedback"]
    pub feedback: FloatParam,
    #[id = "prism_color"]
    pub color: FloatParam,
    #[id = "prism_motion"]
    pub motion: FloatParam,
    #[id = "prism_width"]
    pub width: FloatParam,
    #[id = "prism_detune"]
    pub detune: FloatParam,
    #[id = "prism_phase"]
    pub phase: FloatParam,
    #[id = "prism_decay"]
    pub decay: FloatParam,
    #[id = "prism_level"]
    pub level: FloatParam,
    #[id = "prism_head0"]
    pub head0: FloatParam,
    #[id = "prism_head1"]
    pub head1: FloatParam,
    #[id = "prism_head2"]
    pub head2: FloatParam,
    #[id = "prism_head3"]
    pub head3: FloatParam,
    #[id = "prism_hold"]
    pub hold: FloatParam,
    #[id = "prism_evolve"]
    pub evolve: FloatParam,
    #[id = "prism_drone"]
    pub drone: FloatParam,
    #[id = "prism_mode"]
    pub mode: FloatParam,
}
impl Default for PrismControls {
    fn default() -> Self {
        Self {
            pitch: FloatParam::new(
                "Frequency",
                110.0 as f32,
                FloatRange::Skewed {
                    min: 25.0 as f32,
                    max: 2000.0 as f32,
                    factor: FloatRange::skew_factor(-2.),
                },
            ),
            context: FloatParam::new(
                "Context",
                0.65 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            focus: FloatParam::new(
                "Focus",
                0.55 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            depth: FloatParam::new(
                "Attention",
                0.62 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            feedback: FloatParam::new(
                "Recursion",
                0.58 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            color: FloatParam::new(
                "Color",
                0.38 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            motion: FloatParam::new(
                "Drift",
                0.24 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            width: FloatParam::new(
                "Stereo",
                0.8 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            detune: FloatParam::new(
                "L/R detune",
                8.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 35.0 as f32,
                },
            ),
            phase: FloatParam::new(
                "Right phase",
                0.17 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            decay: FloatParam::new(
                "Tail",
                0.55 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            level: FloatParam::new(
                "Output dB",
                -18.0 as f32,
                FloatRange::Linear {
                    min: -48.0 as f32,
                    max: -6.0 as f32,
                },
            ),
            head0: FloatParam::new(
                "Phase head",
                1.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            )
            .with_step_size(1.),
            head1: FloatParam::new(
                "Contour head",
                1.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            )
            .with_step_size(1.),
            head2: FloatParam::new(
                "Distance head",
                1.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            )
            .with_step_size(1.),
            head3: FloatParam::new(
                "Contrast head",
                1.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            )
            .with_step_size(1.),
            hold: FloatParam::new(
                "Hold memory",
                0.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            )
            .with_step_size(1.),
            evolve: FloatParam::new(
                "Evolve",
                1.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            )
            .with_step_size(1.),
            drone: FloatParam::new(
                "Drone",
                1.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            )
            .with_step_size(1.),
            mode: FloatParam::new(
                "Color transform",
                0.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 3.0 as f32,
                },
            )
            .with_step_size(1.),
        }
    }
}
impl PrismControls {
    pub fn floats(&self) -> Vec<&FloatParam> {
        vec![
            &self.pitch,
            &self.context,
            &self.focus,
            &self.depth,
            &self.feedback,
            &self.color,
            &self.motion,
            &self.width,
            &self.detune,
            &self.phase,
            &self.decay,
            &self.level,
            &self.head0,
            &self.head1,
            &self.head2,
            &self.head3,
            &self.hold,
            &self.evolve,
            &self.drone,
            &self.mode,
        ]
    }
}
#[derive(Params)]
pub struct LoomControls {
    #[id = "loom_pitch"]
    pub pitch: FloatParam,
    #[id = "loom_bottleneck"]
    pub bottleneck: FloatParam,
    #[id = "loom_skip"]
    pub skip: FloatParam,
    #[id = "loom_color"]
    pub color: FloatParam,
    #[id = "loom_feedback"]
    pub feedback: FloatParam,
    #[id = "loom_rate"]
    pub rate: FloatParam,
    #[id = "loom_fine"]
    pub fine: FloatParam,
    #[id = "loom_middle"]
    pub middle: FloatParam,
    #[id = "loom_coarse"]
    pub coarse: FloatParam,
    #[id = "loom_detail"]
    pub detail: FloatParam,
    #[id = "loom_motion"]
    pub motion: FloatParam,
    #[id = "loom_width"]
    pub width: FloatParam,
    #[id = "loom_detune"]
    pub detune: FloatParam,
    #[id = "loom_phase"]
    pub phase: FloatParam,
    #[id = "loom_decay"]
    pub decay: FloatParam,
    #[id = "loom_level"]
    pub level: FloatParam,
    #[id = "loom_mode"]
    pub mode: FloatParam,
    #[id = "loom_freeze"]
    pub freeze: FloatParam,
    #[id = "loom_drone"]
    pub drone: FloatParam,
}
impl Default for LoomControls {
    fn default() -> Self {
        Self {
            pitch: FloatParam::new(
                "Frequency",
                110.0 as f32,
                FloatRange::Skewed {
                    min: 25.0 as f32,
                    max: 2000.0 as f32,
                    factor: FloatRange::skew_factor(-2.),
                },
            ),
            bottleneck: FloatParam::new(
                "Bottleneck",
                4.0 as f32,
                FloatRange::Linear {
                    min: 3.0 as f32,
                    max: 6.0 as f32,
                },
            )
            .with_step_size(1.),
            skip: FloatParam::new(
                "Skip",
                0.65 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            color: FloatParam::new(
                "Color",
                0.38 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            feedback: FloatParam::new(
                "Recursion",
                0.64 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            rate: FloatParam::new(
                "Rebuild rate",
                0.68 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            fine: FloatParam::new(
                "Fine skips",
                0.8 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            middle: FloatParam::new(
                "Middle skips",
                0.65 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            coarse: FloatParam::new(
                "Coarse skips",
                0.7 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            detail: FloatParam::new(
                "Seed detail",
                0.22 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            motion: FloatParam::new(
                "Drift",
                0.2 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            width: FloatParam::new(
                "Stereo",
                0.8 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            detune: FloatParam::new(
                "L/R detune",
                8.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 35.0 as f32,
                },
            ),
            phase: FloatParam::new(
                "Right phase",
                0.13 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            decay: FloatParam::new(
                "Tail",
                0.6 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            ),
            level: FloatParam::new(
                "Output dB",
                -18.0 as f32,
                FloatRange::Linear {
                    min: -48.0 as f32,
                    max: -6.0 as f32,
                },
            ),
            mode: FloatParam::new(
                "Color transform",
                0.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 3.0 as f32,
                },
            )
            .with_step_size(1.),
            freeze: FloatParam::new(
                "Freeze",
                0.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            )
            .with_step_size(1.),
            drone: FloatParam::new(
                "Drone",
                1.0 as f32,
                FloatRange::Linear {
                    min: 0.0 as f32,
                    max: 1.0 as f32,
                },
            )
            .with_step_size(1.),
        }
    }
}
impl LoomControls {
    pub fn floats(&self) -> Vec<&FloatParam> {
        vec![
            &self.pitch,
            &self.bottleneck,
            &self.skip,
            &self.color,
            &self.feedback,
            &self.rate,
            &self.fine,
            &self.middle,
            &self.coarse,
            &self.detail,
            &self.motion,
            &self.width,
            &self.detune,
            &self.phase,
            &self.decay,
            &self.level,
            &self.mode,
            &self.freeze,
            &self.drone,
        ]
    }
}
#[derive(Params)]
pub struct PercolationControls {
#[id = "percolation_rate"] pub rate: FloatParam,
#[id = "percolation_density"] pub density: FloatParam,
#[id = "percolation_gradient"] pub gradient: FloatParam,
#[id = "percolation_fresh"] pub fresh: FloatParam,
#[id = "percolation_channel"] pub channel: FloatParam,
#[id = "percolation_smooth"] pub smooth: FloatParam,
#[id = "percolation_volume"] pub volume: FloatParam,
#[id = "percolation_pitch_offset"] pub pitch_offset: FloatParam,
}
impl Default for PercolationControls {fn default()->Self{Self{
rate:FloatParam::new("Circuit rate at C3",130.8127826503f32,FloatRange::Skewed{min:0.25f32,max:2000.0f32,factor:FloatRange::skew_factor(-2.)}),
density:FloatParam::new("Centre density",0.6f32,FloatRange::Linear{min:0.0f32,max:1.0f32}),
gradient:FloatParam::new("Density gradient",0.4f32,FloatRange::Linear{min:0.0f32,max:1.0f32}),
fresh:FloatParam::new("New forest each cycle",1.0f32,FloatRange::Linear{min:0.0f32,max:1.0f32}).with_step_size(1.),
channel:FloatParam::new("Binary readout",0.0f32,FloatRange::Linear{min:0.0f32,max:3.0f32}).with_step_size(1.),
smooth:FloatParam::new("Edge softness",0.15f32,FloatRange::Linear{min:0.0f32,max:1.0f32}),
volume:FloatParam::new("Output level",0.45f32,FloatRange::Linear{min:0.0f32,max:1.0f32}),
pitch_offset:FloatParam::new("Pitch offset",0.0f32,FloatRange::Linear{min:-24.0f32,max:24.0f32}),
}}}
impl PercolationControls {pub fn floats(&self)->Vec<&FloatParam>{vec![&self.rate,&self.density,&self.gradient,&self.fresh,&self.channel,&self.smooth,&self.volume,&self.pitch_offset]}}
#[derive(Params)]
pub struct UbiquitinControls {
#[id="ubiquitin_modes"]pub modes:FloatParam,
#[id="ubiquitin_band"]pub band:FloatParam,
#[id="ubiquitin_mapping"]pub mapping:FloatParam,
#[id="ubiquitin_low"]pub low:FloatParam,
#[id="ubiquitin_high"]pub high:FloatParam,
#[id="ubiquitin_excitation"]pub excitation:FloatParam,
#[id="ubiquitin_axis"]pub axis:FloatParam,
#[id="ubiquitin_level"]pub level:FloatParam,
#[id="ubiquitin_release"]pub release:FloatParam,
}
impl Default for UbiquitinControls{fn default()->Self{Self{
modes:FloatParam::new("Active modes",2.0f32,FloatRange::Linear{min:0.0f32,max:3.0f32}).with_step_size(1.),
band:FloatParam::new("Molecular band",0.0f32,FloatRange::Linear{min:0.0f32,max:1.0f32}).with_step_size(1.),
mapping:FloatParam::new("Frequency mapping",0.0f32,FloatRange::Linear{min:0.0f32,max:1.0f32}).with_step_size(1.),
low:FloatParam::new("Mapped floor",40.0f32,FloatRange::Skewed{min:10.0f32,max:18000.0f32,factor:FloatRange::skew_factor(-2.)}),
high:FloatParam::new("Mapped ceiling",14000.0f32,FloatRange::Skewed{min:11.0f32,max:22000.0f32,factor:FloatRange::skew_factor(-2.)}),
excitation:FloatParam::new("Excitation",0.0f32,FloatRange::Linear{min:0.0f32,max:1.0f32}).with_step_size(1.),
axis:FloatParam::new("Field direction",0.0f32,FloatRange::Linear{min:0.0f32,max:2.0f32}).with_step_size(1.),
level:FloatParam::new("Output level",0.65f32,FloatRange::Linear{min:0.0f32,max:1.0f32}),
release:FloatParam::new("Release",0.35f32,FloatRange::Skewed{min:0.03f32,max:8.0f32,factor:FloatRange::skew_factor(-2.)}),
}}}
impl UbiquitinControls{pub fn floats(&self)->Vec<&FloatParam>{vec![&self.modes,&self.band,&self.mapping,&self.low,&self.high,&self.excitation,&self.axis,&self.level,&self.release]}}
#[derive(Params)]
pub struct MoonshineControls {
#[id="moonshine_class"] pub class: FloatParam,
#[id="moonshine_morph"] pub morph: FloatParam,
#[id="moonshine_stride"] pub stride: FloatParam,
#[id="moonshine_phase"] pub phase: FloatParam,
#[id="moonshine_brightness"] pub brightness: FloatParam,
#[id="moonshine_focus"] pub focus: FloatParam,
#[id="moonshine_width"] pub width: FloatParam,
#[id="moonshine_motion"] pub motion: FloatParam,
#[id="moonshine_resonance"] pub resonance: FloatParam,
#[id="moonshine_formant"] pub formant: FloatParam,
#[id="moonshine_depth"] pub depth: FloatParam,
#[id="moonshine_volume"] pub volume: FloatParam,
#[id="moonshine_group"] pub group: FloatParam,
#[id="moonshine_note"] pub note: FloatParam,
#[id="moonshine_central"] pub central: FloatParam,
}
impl Default for MoonshineControls {fn default()->Self {Self {
class: FloatParam::new("Monster class",6.0f32,FloatRange::Linear{min:0.0f32,max:12.0f32}).with_step_size(1.),
morph: FloatParam::new("Morph",0.0f32,FloatRange::Linear{min:0.0f32,max:1.0f32}),
stride: FloatParam::new("Orbit stride",1.0f32,FloatRange::Linear{min:0.15f32,max:3.0f32}),
phase: FloatParam::new("Orbit phase",0.13f32,FloatRange::Linear{min:-1.0f32,max:1.0f32}),
brightness: FloatParam::new("Brightness",0.67f32,FloatRange::Linear{min:0.0f32,max:1.0f32}),
focus: FloatParam::new("Spectral focus",0.85f32,FloatRange::Linear{min:0.0f32,max:1.0f32}),
width: FloatParam::new("Stereo width",0.38f32,FloatRange::Linear{min:0.0f32,max:1.0f32}),
motion: FloatParam::new("Orbit motion",0.18f32,FloatRange::Linear{min:0.0f32,max:1.0f32}),
resonance: FloatParam::new("Resonance",0.35f32,FloatRange::Linear{min:0.0f32,max:1.0f32}),
formant: FloatParam::new("Formant",8.0f32,FloatRange::Linear{min:2.0f32,max:32.0f32}),
depth: FloatParam::new("Probe depth",0.35f32,FloatRange::Linear{min:0.0f32,max:1.0f32}),
volume: FloatParam::new("Output level",0.28f32,FloatRange::Linear{min:0.0f32,max:1.0f32}),
group: FloatParam::new("Subgroup element (low 24 bits)",4097.0f32,FloatRange::Linear{min:0.0f32,max:16777215.0f32}).with_step_size(1.),
note: FloatParam::new("Manual MIDI note",45.0f32,FloatRange::Linear{min:24.0f32,max:96.0f32}).with_step_size(1.),
central: FloatParam::new("Subgroup central sign",0.,FloatRange::Linear{min:0.,max:1.}).with_step_size(1.),
}}}
impl MoonshineControls {pub fn floats(&self)->Vec<&FloatParam>{vec![&self.class,&self.morph,&self.stride,&self.phase,&self.brightness,&self.focus,&self.width,&self.motion,&self.resonance,&self.formant,&self.depth,&self.volume,&self.group,&self.note,&self.central]}}
#[derive(Params)]
pub struct PneumaControls {
    #[id="pneuma_pressure_pa"] pub pressure_pa: FloatParam,
    #[id="pneuma_modulator_pressure_pa"] pub modulator_pressure_pa: FloatParam,
    #[id="pneuma_carrier_gap_mm"] pub carrier_gap_mm: FloatParam,
    #[id="pneuma_modulator_gap_mm"] pub modulator_gap_mm: FloatParam,
    #[id="pneuma_jet_width_mm"] pub jet_width_mm: FloatParam,
    #[id="pneuma_coupling"] pub coupling: FloatParam,
    #[id="pneuma_feedback"] pub feedback: FloatParam,
    #[id="pneuma_coupling_length_mm"] pub coupling_length_mm: FloatParam,
    #[id="pneuma_loss"] pub loss: FloatParam,
    #[id="pneuma_edge_offset"] pub edge_offset: FloatParam,
    #[id="pneuma_noise"] pub noise: FloatParam,
    #[id="pneuma_volume"] pub volume: FloatParam,
    #[id="pneuma_gate"] pub gate: FloatParam,
    #[id="pneuma_monitor"] pub monitor: FloatParam,
}
impl Default for PneumaControls {fn default()->Self {Self {
    pressure_pa: FloatParam::new("Carrier supply pressure",180.0,FloatRange::Linear{min:0.0,max:700.0}),
    modulator_pressure_pa: FloatParam::new("Modulator supply pressure",150.0,FloatRange::Linear{min:0.0,max:700.0}),
    carrier_gap_mm: FloatParam::new("Carrier edge distance",8.0,FloatRange::Linear{min:2.0,max:22.0}),
    modulator_gap_mm: FloatParam::new("Modulator edge distance",6.0,FloatRange::Linear{min:2.0,max:22.0}),
    jet_width_mm: FloatParam::new("Nozzle width",1.5,FloatRange::Linear{min:0.5,max:3.0}),
    coupling: FloatParam::new("Pressure coupling",0.55,FloatRange::Linear{min:0.0,max:1.0}),
    feedback: FloatParam::new("Return coupling",0.0,FloatRange::Linear{min:0.0,max:1.0}),
    coupling_length_mm: FloatParam::new("Passage length",70.0,FloatRange::Linear{min:5.0,max:300.0}),
    loss: FloatParam::new("Acoustic loss",0.22,FloatRange::Linear{min:0.0,max:1.0}),
    edge_offset: FloatParam::new("Edge offset",0.1,FloatRange::Linear{min:-1.0,max:1.0}),
    noise: FloatParam::new("Breath noise",0.08,FloatRange::Linear{min:0.0,max:1.0}),
    volume: FloatParam::new("Output level",0.5,FloatRange::Linear{min:0.0,max:1.0}),
    gate: FloatParam::new("Breath",1.0,FloatRange::Linear{min:0.0,max:1.0}),
    monitor: FloatParam::new("Listen",0.0,FloatRange::Linear{min:0.0,max:2.0}).with_step_size(1.),
}}}
impl PneumaControls {pub fn floats(&self)->Vec<&FloatParam>{vec![&self.pressure_pa,&self.modulator_pressure_pa,&self.carrier_gap_mm,&self.modulator_gap_mm,&self.jet_width_mm,&self.coupling,&self.feedback,&self.coupling_length_mm,&self.loss,&self.edge_offset,&self.noise,&self.volume,&self.gate,&self.monitor]}}
#[derive(Params)]
pub struct QuadratureControls {
    #[id="quadrature_theta"] pub theta: FloatParam,
    #[id="quadrature_gamma"] pub gamma: FloatParam,
    #[id="quadrature_carrier"] pub carrier: FloatParam,
    #[id="quadrature_wave_a"] pub wave_a: FloatParam,
    #[id="quadrature_wave_b"] pub wave_b: FloatParam,
    #[id="quadrature_brightness_a"] pub brightness_a: FloatParam,
    #[id="quadrature_brightness_b"] pub brightness_b: FloatParam,
    #[id="quadrature_level_a"] pub level_a: FloatParam,
    #[id="quadrature_level_b"] pub level_b: FloatParam,
    #[id="quadrature_interval"] pub interval: FloatParam,
    #[id="quadrature_volume"] pub volume: FloatParam,
    #[id="quadrature_monitor"] pub monitor: FloatParam,
    #[id="quadrature_rotate"] pub rotate: FloatParam,
    #[id="quadrature_scanrate"] pub scanrate: FloatParam,
    #[id="quadrature_audio_input"] pub audio_input: FloatParam,
}
impl Default for QuadratureControls {fn default()->Self{Self{
    theta: FloatParam::new("Receiver phase",0.0,FloatRange::Linear{min:0.0,max:360.0}),
    gamma: FloatParam::new("Encoding separation",90.0,FloatRange::Linear{min:0.0,max:180.0}),
    carrier: FloatParam::new("Carrier Hz",6000.0,FloatRange::Linear{min:2000.0,max:40000.0}),
    wave_a: FloatParam::new("A wave",0.0,FloatRange::Linear{min:0.0,max:4.0}).with_step_size(1.),
    wave_b: FloatParam::new("B wave",2.0,FloatRange::Linear{min:0.0,max:4.0}).with_step_size(1.),
    brightness_a: FloatParam::new("A brightness",0.65,FloatRange::Linear{min:0.0,max:1.0}),
    brightness_b: FloatParam::new("B brightness",0.85,FloatRange::Linear{min:0.0,max:1.0}),
    level_a: FloatParam::new("A level",0.8,FloatRange::Linear{min:0.0,max:1.0}),
    level_b: FloatParam::new("B level",0.8,FloatRange::Linear{min:0.0,max:1.0}),
    interval: FloatParam::new("B interval (semitones)",7.0,FloatRange::Linear{min:-12.0,max:12.0}),
    volume: FloatParam::new("Output level",0.28,FloatRange::Linear{min:0.0,max:0.65}),
    monitor: FloatParam::new("Listen",0.0,FloatRange::Linear{min:0.0,max:3.0}).with_step_size(1.),
    rotate: FloatParam::new("Auto rotate",0.0,FloatRange::Linear{min:0.0,max:1.0}).with_step_size(1.),
    scanrate: FloatParam::new("Rotation / second",0.12,FloatRange::Linear{min:0.02,max:2.0}),
    audio_input: FloatParam::new("Audio Input",0.0,FloatRange::Linear{min:0.0,max:1.0}).with_step_size(1.),
}}}
impl QuadratureControls {pub fn floats(&self)->Vec<&FloatParam>{vec![&self.theta,&self.gamma,&self.carrier,&self.wave_a,&self.wave_b,&self.brightness_a,&self.brightness_b,&self.level_a,&self.level_b,&self.interval,&self.volume,&self.monitor,&self.rotate,&self.scanrate,&self.audio_input]}}
#[derive(Params)]
pub struct KatanaControls {
 #[id="katana_position"] pub position: FloatParam,
 #[id="katana_depth"] pub depth: FloatParam,
 #[id="katana_rate"] pub rate: FloatParam,
 #[id="katana_speed"] pub speed: FloatParam,
 #[id="katana_angle"] pub angle: FloatParam,
 #[id="katana_texture"] pub texture: FloatParam,
 #[id="katana_width"] pub width: FloatParam,
 #[id="katana_volume"] pub volume: FloatParam,
 #[id="katana_pair"] pub pair: FloatParam,
 #[id="katana_material_a"] pub material_a: FloatParam,
 #[id="katana_shape_a"] pub shape_a: FloatParam,
 #[id="katana_material_b"] pub material_b: FloatParam,
 #[id="katana_shape_b"] pub shape_b: FloatParam,
}
impl Default for KatanaControls {fn default()->Self{Self{
 position: FloatParam::new("Interaction position",-0.55,FloatRange::Linear{min:-1.0,max:1.0}),
 depth: FloatParam::new("Motion depth",1.0,FloatRange::Linear{min:0.0,max:1.5}),
 rate: FloatParam::new("Motion rate · Hz",2.0,FloatRange::Linear{min:0.0,max:1200.0}),
 speed: FloatParam::new("Impact speed · m/s",10.0,FloatRange::Linear{min:0.0,max:40.0}),
 angle: FloatParam::new("Contact angle",61.0,FloatRange::Linear{min:0.0,max:90.0}),
 texture: FloatParam::new("Sustained excitation",0.32,FloatRange::Linear{min:0.0,max:1.0}),
 width: FloatParam::new("Compression width",0.035,FloatRange::Linear{min:0.002,max:0.5}),
 volume: FloatParam::new("Output",0.75,FloatRange::Linear{min:0.0,max:1.0}),
 pair: FloatParam::new("Specimen dimensions",0.0,FloatRange::Linear{min:0.0,max:2.0}).with_step_size(1.),
 material_a: FloatParam::new("A material",0.0,FloatRange::Linear{min:0.0,max:5.0}).with_step_size(1.),
 shape_a: FloatParam::new("A shape",0.0,FloatRange::Linear{min:0.0,max:3.0}).with_step_size(1.),
 material_b: FloatParam::new("B material",0.0,FloatRange::Linear{min:0.0,max:5.0}).with_step_size(1.),
 shape_b: FloatParam::new("B shape",0.0,FloatRange::Linear{min:0.0,max:3.0}).with_step_size(1.),
}}}
impl KatanaControls {pub fn floats(&self)->Vec<&FloatParam>{vec![&self.position,&self.depth,&self.rate,&self.speed,&self.angle,&self.texture,&self.width,&self.volume,&self.pair,&self.material_a,&self.shape_a,&self.material_b,&self.shape_b]}}
#[derive(Params)]
pub struct SodaControls {
 #[id="soda_rate"] pub rate: FloatParam,
 #[id="soda_depth"] pub depth: FloatParam,
 #[id="soda_bias"] pub bias: FloatParam,
 #[id="soda_flow"] pub flow: FloatParam,
 #[id="soda_radius"] pub radius: FloatParam,
 #[id="soda_spread"] pub spread: FloatParam,
 #[id="soda_coupling"] pub coupling: FloatParam,
 #[id="soda_cavities"] pub cavities: FloatParam,
 #[id="soda_turbulence"] pub turbulence: FloatParam,
 #[id="soda_viscosity"] pub viscosity: FloatParam,
 #[id="soda_gas"] pub gas: FloatParam,
 #[id="soda_mix"] pub mix: FloatParam,
 #[id="soda_volume"] pub volume: FloatParam,
 #[id="soda_gate"] pub gate: FloatParam,
 #[id="soda_liquid_a"] pub liquid_a: FloatParam,
 #[id="soda_liquid_b"] pub liquid_b: FloatParam,
 #[id="soda_listener"] pub listener: FloatParam,
}
impl Default for SodaControls {fn default()->Self{Self{
 rate: FloatParam::new("Pressure cycle · Hz",32.0,FloatRange::Skewed{min:0.0,max:1000.0,factor:FloatRange::skew_factor(-2.)}),
 depth: FloatParam::new("Pressure swing · kPa",42.0,FloatRange::Linear{min:0.0,max:140.0}),
 bias: FloatParam::new("Mean absolute pressure · kPa",101.0,FloatRange::Linear{min:15.0,max:240.0}),
 flow: FloatParam::new("Opposing jet speed · m/s",5.0,FloatRange::Linear{min:0.0,max:20.0}),
 radius: FloatParam::new("Reference bubble radius · mm",4.4,FloatRange::Skewed{min:1.0,max:16.0,factor:FloatRange::skew_factor(-2.)}),
 spread: FloatParam::new("Radius dispersion",0.64,FloatRange::Linear{min:0.0,max:1.0}),
 coupling: FloatParam::new("Acoustic coupling",0.55,FloatRange::Linear{min:0.0,max:1.0}),
 cavities: FloatParam::new("Vapor nucleation",0.45,FloatRange::Linear{min:0.0,max:1.0}),
 turbulence: FloatParam::new("Flow turbulence",0.46,FloatRange::Linear{min:0.0,max:1.0}),
 viscosity: FloatParam::new("Viscosity multiplier",1.0,FloatRange::Skewed{min:0.25,max:12.0,factor:FloatRange::skew_factor(-2.)}),
 gas: FloatParam::new("Gas / cavity radiation balance",0.65,FloatRange::Linear{min:0.0,max:1.0}),
 mix: FloatParam::new("Reflected pressure",0.8,FloatRange::Linear{min:0.0,max:1.0}),
 volume: FloatParam::new("Listening gain",0.68,FloatRange::Linear{min:0.0,max:1.0}),
 gate: FloatParam::new("Hold pressure",0.0,FloatRange::Linear{min:0.0,max:1.0}).with_step_size(1.),
 liquid_a: FloatParam::new("Liquid A",0.0,FloatRange::Linear{min:0.0,max:3.0}).with_step_size(1.),
 liquid_b: FloatParam::new("Liquid B",0.0,FloatRange::Linear{min:0.0,max:3.0}).with_step_size(1.),
 listener: FloatParam::new("Listening position",0.0,FloatRange::Linear{min:0.0,max:1.0}).with_step_size(1.),
}}}
impl SodaControls {pub fn floats(&self)->Vec<&FloatParam>{vec![&self.rate,&self.depth,&self.bias,&self.flow,&self.radius,&self.spread,&self.coupling,&self.cavities,&self.turbulence,&self.viscosity,&self.gas,&self.mix,&self.volume,&self.gate,&self.liquid_a,&self.liquid_b,&self.listener]}}
#[derive(Params)]
pub struct GlassworkControls {
 #[id="glasswork_load"] pub load: FloatParam,
 #[id="glasswork_rate"] pub rate: FloatParam,
 #[id="glasswork_depth"] pub depth: FloatParam,
 #[id="glasswork_regen"] pub regen: FloatParam,
 #[id="glasswork_branch"] pub branch: FloatParam,
 #[id="glasswork_sweep"] pub sweep: FloatParam,
 #[id="glasswork_position"] pub position: FloatParam,
 #[id="glasswork_ring"] pub ring: FloatParam,
 #[id="glasswork_crack"] pub crack: FloatParam,
 #[id="glasswork_volume"] pub volume: FloatParam,
 #[id="glasswork_material"] pub material: FloatParam,
 #[id="glasswork_shape_a"] pub shape_a: FloatParam,
 #[id="glasswork_shape_b"] pub shape_b: FloatParam,
 #[id="glasswork_room"] pub room: FloatParam,
 #[id="glasswork_gate"] pub gate: FloatParam,
}
impl Default for GlassworkControls {fn default()->Self{Self{
 load: FloatParam::new("Load · indentation / 20 µm",0.68,FloatRange::Linear{min:0.0,max:1.45}),
 rate: FloatParam::new("Cycle rate · Hz",5.0,FloatRange::Skewed{min:0.0,max:650.0,factor:FloatRange::skew_factor(-2.)}),
 depth: FloatParam::new("Indentation modulation",0.28,FloatRange::Linear{min:0.0,max:0.9}),
 regen: FloatParam::new("Regeneration · s⁻¹",2.0,FloatRange::Linear{min:0.0,max:9.0}),
 branch: FloatParam::new("Crack tip coupling",0.65,FloatRange::Linear{min:0.0,max:1.0}),
 sweep: FloatParam::new("Contact travel",0.16,FloatRange::Linear{min:0.0,max:1.0}),
 position: FloatParam::new("Contact position",0.43,FloatRange::Linear{min:0.12,max:0.88}),
 ring: FloatParam::new("Plate radiation",0.62,FloatRange::Linear{min:0.0,max:1.0}),
 crack: FloatParam::new("Acoustic emission",0.84,FloatRange::Linear{min:0.0,max:1.0}),
 volume: FloatParam::new("Output",0.65,FloatRange::Linear{min:0.0,max:1.0}),
 material: FloatParam::new("Glass composition",0.0,FloatRange::Linear{min:0.0,max:3.0}).with_step_size(1.),
 shape_a: FloatParam::new("Body A",0.0,FloatRange::Linear{min:0.0,max:3.0}).with_step_size(1.),
 shape_b: FloatParam::new("Body B",2.0,FloatRange::Linear{min:0.0,max:3.0}).with_step_size(1.),
 room: FloatParam::new("Acoustic space",1.0,FloatRange::Linear{min:0.0,max:2.0}).with_step_size(1.),
 gate: FloatParam::new("Hold load",0.0,FloatRange::Linear{min:0.0,max:1.0}).with_step_size(1.),
}}}
impl GlassworkControls {pub fn floats(&self)->Vec<&FloatParam>{vec![&self.load,&self.rate,&self.depth,&self.regen,&self.branch,&self.sweep,&self.position,&self.ring,&self.crack,&self.volume,&self.material,&self.shape_a,&self.shape_b,&self.room,&self.gate]}}
#[derive(Params)]
pub struct ElasticizedControls {
 #[id="elasticized_compression"] pub compression: FloatParam,
 #[id="elasticized_speed"] pub speed: FloatParam,
 #[id="elasticized_adhesion"] pub adhesion: FloatParam,
 #[id="elasticized_roughness"] pub roughness: FloatParam,
 #[id="elasticized_radius"] pub radius: FloatParam,
 #[id="elasticized_thickness"] pub thickness: FloatParam,
 #[id="elasticized_motion"] pub motion: FloatParam,
 #[id="elasticized_rate"] pub rate: FloatParam,
 #[id="elasticized_tilt"] pub tilt: FloatParam,
 #[id="elasticized_volume"] pub volume: FloatParam,
 #[id="elasticized_ring"] pub ring: FloatParam,
 #[id="elasticized_rubber"] pub rubber: FloatParam,
 #[id="elasticized_steel"] pub steel: FloatParam,
 #[id="elasticized_room"] pub room: FloatParam,
 #[id="elasticized_contact"] pub contact: FloatParam,
}
impl Default for ElasticizedControls {fn default()->Self{Self{
 compression: FloatParam::new("Compression",0.24,FloatRange::Linear{min:-0.05,max:0.55}),
 speed: FloatParam::new("Slip drive · m/s",0.22,FloatRange::Skewed{min:0.0,max:6.0,factor:FloatRange::skew_factor(-2.)}),
 adhesion: FloatParam::new("Adhesion",0.86,FloatRange::Linear{min:0.0,max:1.0}),
 roughness: FloatParam::new("Surface roughness",0.31,FloatRange::Linear{min:0.0,max:1.0}),
 radius: FloatParam::new("Pad radius · mm",6.5,FloatRange::Linear{min:3.0,max:13.0}),
 thickness: FloatParam::new("Pad thickness · mm",8.0,FloatRange::Linear{min:3.0,max:20.0}),
 motion: FloatParam::new("Normal oscillation depth",0.0,FloatRange::Linear{min:0.0,max:0.55}),
 rate: FloatParam::new("Normal oscillation · Hz",2.0,FloatRange::Skewed{min:0.0,max:900.0,factor:FloatRange::skew_factor(-2.)}),
 tilt: FloatParam::new("Load asymmetry",0.18,FloatRange::Linear{min:0.0,max:1.0}),
 volume: FloatParam::new("Output",0.72,FloatRange::Linear{min:0.0,max:1.0}),
 ring: FloatParam::new("Steel radiation",0.62,FloatRange::Linear{min:0.0,max:1.0}),
 rubber: FloatParam::new("Rubber compound",0.0,FloatRange::Linear{min:0.0,max:3.0}).with_step_size(1.),
 steel: FloatParam::new("Steel body",0.0,FloatRange::Linear{min:0.0,max:3.0}).with_step_size(1.),
 room: FloatParam::new("Acoustic space",1.0,FloatRange::Linear{min:0.0,max:2.0}).with_step_size(1.),
 contact: FloatParam::new("Hold contact",0.0,FloatRange::Linear{min:0.0,max:1.0}).with_step_size(1.),
}}}
impl ElasticizedControls {pub fn floats(&self)->Vec<&FloatParam>{vec![&self.compression,&self.speed,&self.adhesion,&self.roughness,&self.radius,&self.thickness,&self.motion,&self.rate,&self.tilt,&self.volume,&self.ring,&self.rubber,&self.steel,&self.room,&self.contact]}}
#[derive(Params, Default)]
pub struct EngineControls {
    #[nested(group = "Kick Foundry")]
    pub kick: KickControls,
    #[nested(group = "Chain")]
    pub chain: ChainControls,
    #[nested(group = "Airtrace")]
    pub airtrace: AirtraceControls,
    #[nested(group = "Egress")]
    pub egress: EgressControls,
    #[nested(group = "Snowflake")]
    pub snow: SnowControls,
    #[nested(group = "Thermoacoustic Tube")]
    pub tube: TubeControls,
    #[nested(group = "Excitable Ring")]
    pub excitable: ExcitableControls,
    #[nested(group = "Soliton Racetrack")]
    pub soliton: SolitonControls,
    #[nested(group = "Thriftshop Synth")]
    pub omni: OmniControls,
    #[nested(group = "Material Piano")]
    pub piano: PianoControls,
    #[nested(group = "EMBER")]
    pub ember: EmberControls,
    #[nested(group = "Learning Oscillator")]
    pub learning: LearningControls,
    #[nested(group = "CONTACT")]
    pub contact: ContactControls,
    #[nested(group = "State Garden")]
    pub garden: GardenControls,
    #[nested(group = "Prism Attention")]
    pub prism: PrismControls,
    #[nested(group = "Color Loom")]
    pub loom: LoomControls,
    #[nested(group = "Percolation Oscillator")]
    pub percolation: PercolationControls,
    #[nested(group="Ubiquitin")]
    pub ubiquitin: UbiquitinControls,
    #[nested(group="Moonshine")]
    pub moonshine: MoonshineControls,
    #[nested(group="PNEUMA")]
    pub pneuma: PneumaControls,
    #[nested(group="Quadrature")]
    pub quadrature: QuadratureControls,
    #[nested(group="Katana")]
    pub katana: KatanaControls,
    #[nested(group="Soda")]
    pub soda: SodaControls,
    #[nested(group="Glasswork")]
    pub glasswork: GlassworkControls,
    #[nested(group="Elasticized")]
    pub elasticized: ElasticizedControls,
}
impl EngineControls {
    pub fn floats(&self, e: Engine) -> Vec<&FloatParam> {
        match e {
            Engine::Kick => self.kick.floats(),
            Engine::Chain => self.chain.floats(),
            Engine::Airtrace => self.airtrace.floats(),
            Engine::Egress => self.egress.floats(),
            Engine::Snow => self.snow.floats(),
            Engine::Tube => self.tube.floats(),
            Engine::Excitable => self.excitable.floats(),
            Engine::Soliton => self.soliton.floats(),
            Engine::Omni => self.omni.floats(),
            Engine::Piano => self.piano.floats(),
            Engine::Ember => self.ember.floats(),
            Engine::Learning => self.learning.floats(),
            Engine::Contact => self.contact.floats(),
            Engine::Garden => self.garden.floats(),
            Engine::Prism => self.prism.floats(),
            Engine::Loom => self.loom.floats(),
            Engine::Percolation => self.percolation.floats(),
            Engine::Pneuma => self.pneuma.floats(),
            Engine::Quadrature => self.quadrature.floats(),
            Engine::Katana => self.katana.floats(),
            Engine::Soda => self.soda.floats(),
            Engine::Glasswork => self.glasswork.floats(),
            Engine::Elasticized => self.elasticized.floats(),
            Engine::Moonshine => self.moonshine.floats(),
            Engine::Ubiquitin => self.ubiquitin.floats(),
            _ => vec![],
        }
    }
    pub fn patch(&self, e: Engine, seed: [u32; 4]) -> Patch {
        let mut p = Patch::new(e);
        p.seed = seed;
        if e==Engine::Elasticized {for (i,v) in self.elasticized.floats().iter().enumerate(){p.values[i]=v.value() as f64;}return p;}
        if e==Engine::Glasswork {for (i,v) in self.glasswork.floats().iter().enumerate(){p.values[i]=v.value() as f64;}return p;}
        if e==Engine::Soda {for (i,v) in self.soda.floats().iter().enumerate(){p.values[i]=v.value() as f64;}return p;}
        if e==Engine::Katana {for (i,v) in self.katana.floats().iter().enumerate(){p.values[i]=v.value() as f64;}return p;}
        if e==Engine::Quadrature {for (i,v) in self.quadrature.floats().iter().enumerate(){p.values[i]=v.value() as f64;}return p;}
        if e==Engine::Pneuma {for (i,v) in self.pneuma.floats().iter().enumerate(){p.values[i]=v.value() as f64;}return p;}
        if e==Engine::Moonshine {for (i,v) in self.moonshine.floats().iter().enumerate(){p.values[i]=v.value() as f64;}return p;}
        match e {
            Engine::Ubiquitin=>{p.values[0]=self.ubiquitin.modes.value() as f64;p.values[1]=self.ubiquitin.band.value() as f64;p.values[2]=self.ubiquitin.mapping.value() as f64;p.values[3]=self.ubiquitin.low.value() as f64;p.values[4]=self.ubiquitin.high.value() as f64;p.values[5]=self.ubiquitin.excitation.value() as f64;p.values[6]=self.ubiquitin.axis.value() as f64;p.values[7]=self.ubiquitin.level.value() as f64;p.values[8]=self.ubiquitin.release.value() as f64;},
            Engine::Percolation => {
                p.values[0] = self.percolation.rate.value() as f64;
                p.values[1] = self.percolation.density.value() as f64;
                p.values[2] = self.percolation.gradient.value() as f64;
                p.values[3] = self.percolation.fresh.value() as f64;
                p.values[4] = self.percolation.channel.value() as f64;
                p.values[5] = self.percolation.smooth.value() as f64;
                p.values[6] = self.percolation.volume.value() as f64;
                p.values[7] = self.percolation.pitch_offset.value() as f64;
            },
            Engine::Kick => {
                p.values[0] = self.kick.body.value() as f64;
                p.values[1] = self.kick.beater.value() as f64;
                p.values[2] = self.kick.size.value() as f64;
                p.values[3] = self.kick.tune.value() as f64;
                p.values[4] = self.kick.decay.value() as f64;
                p.values[5] = self.kick.damp.value() as f64;
                p.values[6] = self.kick.shape.value() as f64;
                p.values[7] = self.kick.low.value() as f64;
                p.values[8] = self.kick.air.value() as f64;
                p.values[9] = self.kick.depth.value() as f64;
                p.values[10] = self.kick.position.value() as f64;
                p.values[11] = self.kick.hard.value() as f64;
                p.values[12] = self.kick.mass.value() as f64;
                p.values[13] = self.kick.force.value() as f64;
                p.values[14] = self.kick.impact.value() as f64;
                p.values[15] = self.kick.drop.value() as f64;
                p.values[16] = self.kick.fall.value() as f64;
                p.values[17] = self.kick.tone.value() as f64;
                p.values[18] = self.kick.drive.value() as f64;
                p.values[19] = self.kick.level.value() as f64;
                p.values[20] = self.kick.bpm.value() as f64;
                p.values[21] = self.kick.choke.value() as f64;
                p.values[22] = self.kick.loop_on.value() as f64;
            }
            Engine::Chain => {
                p.values[0] = self.chain.dimension.value() as f64;
                p.values[1] = self.chain.topology.value() as f64;
                p.values[2] = self.chain.mode.value() as f64;
                p.values[3] = self.chain.motion.value() as f64;
                p.values[4] = self.chain.coupling.value() as f64;
                p.values[5] = self.chain.mixing.value() as f64;
                p.values[6] = self.chain.brightness.value() as f64;
                p.values[7] = self.chain.width.value() as f64;
                p.values[8] = self.chain.attack.value() as f64;
                p.values[9] = self.chain.release.value() as f64;
                p.values[10] = self.chain.space.value() as f64;
                p.values[11] = self.chain.volume.value() as f64;
                p.values[12] = self.chain.freeze.value() as f64;
            }
            Engine::Airtrace => {
                p.values[0] = self.airtrace.tune.value() as f64;
                p.values[1] = self.airtrace.near.value() as f64;
                p.values[2] = self.airtrace.pitch.value() as f64;
                p.values[3] = self.airtrace.sweep.value() as f64;
                p.values[4] = self.airtrace.hold.value() as f64;
                p.values[5] = self.airtrace.traffic.value() as f64;
                p.values[6] = self.airtrace.level.value() as f64;
                p.values[7] = self.airtrace.mode.value() as f64;
            }
            Engine::Egress => {
                p.values[0] = self.egress.speed.value() as f64;
                p.values[1] = self.egress.post.value() as f64;
                p.values[2] = self.egress.x.value() as f64;
                p.values[3] = self.egress.y.value() as f64;
                p.values[4] = self.egress.pitch.value() as f64;
                p.values[5] = self.egress.level.value() as f64;
                p.values[6] = self.egress.force.value() as f64;
                p.values[7] = self.egress.softbody.value() as f64;
            }
            Engine::Snow => {
                p.values[0] = self.snow.mode.value() as f64;
                p.values[1] = self.snow.angle.value() as f64;
                p.values[2] = self.snow.melt.value() as f64;
                p.values[3] = self.snow.attack.value() as f64;
                p.values[4] = self.snow.release.value() as f64;
                p.values[5] = self.snow.space.value() as f64;
                p.values[6] = self.snow.volume.value() as f64;
                p.values[7] = self.snow.motor.value() as f64;
                p.values[8] = self.snow.motor_rate.value() as f64;
                p.values[9] = self.snow.random_voice.value() as f64;
                p.values[10] = self.snow.free_motor.value() as f64;
            }
            Engine::Tube => {
                p.values[0] = self.tube.rate.value() as f64;
                p.values[1] = self.tube.heat.value() as f64;
                p.values[2] = self.tube.at.value() as f64;
                p.values[3] = self.tube.lag.value() as f64;
                p.values[4] = self.tube.warm.value() as f64;
                p.values[5] = self.tube.loss.value() as f64;
                p.values[6] = self.tube.level.value() as f64;
                p.values[7] = self.tube.heater.value() as f64;
                p.values[8] = self.tube.speed.value() as f64;
            }
            Engine::Excitable => {
                p.values[0] = self.excitable.rate.value() as f64;
                p.values[1] = self.excitable.threshold.value() as f64;
                p.values[2] = self.excitable.recovery.value() as f64;
                p.values[3] = self.excitable.coupling.value() as f64;
                p.values[4] = self.excitable.drive.value() as f64;
                p.values[5] = self.excitable.level.value() as f64;
                p.values[6] = self.excitable.speed.value() as f64;
                p.values[7] = self.excitable.pattern.value() as f64;
                p.values[8] = self.excitable.pickup.value() as f64;
            }
            Engine::Soliton => {
                p.values[0] = self.soliton.rate.value() as f64;
                p.values[1] = self.soliton.height.value() as f64;
                p.values[2] = self.soliton.beta.value() as f64;
                p.values[3] = self.soliton.loss.value() as f64;
                p.values[4] = self.soliton.level.value() as f64;
                p.values[5] = self.soliton.speed.value() as f64;
                p.values[6] = self.soliton.pattern.value() as f64;
                p.values[7] = self.soliton.pickup.value() as f64;
            }
            Engine::Omni => {
                p.values[0] = self.omni.pulse.value() as f64;
                p.values[1] = self.omni.body.value() as f64;
                p.values[2] = self.omni.cutoff.value() as f64;
                p.values[3] = self.omni.resonance.value() as f64;
                p.values[4] = self.omni.sub.value() as f64;
                p.values[5] = self.omni.attack.value() as f64;
                p.values[6] = self.omni.decay.value() as f64;
                p.values[7] = self.omni.sustain.value() as f64;
                p.values[8] = self.omni.release.value() as f64;
                p.values[9] = self.omni.volume.value() as f64;
            }
            Engine::Piano => {
                p.values[0] = self.piano.hammer.value() as f64;
                p.values[1] = self.piano.stiffness.value() as f64;
                p.values[2] = self.piano.coupling.value() as f64;
                p.values[3] = self.piano.decay.value() as f64;
                p.values[4] = self.piano.memory.value() as f64;
                p.values[5] = self.piano.quantum.value() as f64;
                p.values[6] = self.piano.room.value() as f64;
                p.values[7] = self.piano.volume.value() as f64;
            }
            Engine::Ember => {
                p.values[0] = self.ember.heat.value() as f64;
                p.values[1] = self.ember.air.value() as f64;
                p.values[2] = self.ember.water.value() as f64;
                p.values[3] = self.ember.resin.value() as f64;
                p.values[4] = self.ember.strength.value() as f64;
                p.values[5] = self.ember.spread.value() as f64;
                p.values[6] = self.ember.evolution.value() as f64;
                p.values[7] = self.ember.crackle.value() as f64;
                p.values[8] = self.ember.hiss.value() as f64;
                p.values[9] = self.ember.roar.value() as f64;
                p.values[10] = self.ember.body.value() as f64;
                p.values[11] = self.ember.ring.value() as f64;
                p.values[12] = self.ember.tone.value() as f64;
                p.values[13] = self.ember.space.value() as f64;
                p.values[14] = self.ember.level.value() as f64;
                p.values[15] = self.ember.note.value() as f64;
                p.values[16] = self.ember.material.value() as f64;
                p.values[17] = self.ember.feed.value() as f64;
                p.values[18] = self.ember.drone.value() as f64;
                p.values[19] = self.ember.freeze.value() as f64;
            }
            Engine::Learning => {
                p.values[0] = self.learning.pitch.value() as f64;
                p.values[1] = self.learning.tension.value() as f64;
                p.values[2] = self.learning.momentum.value() as f64;
                p.values[3] = self.learning.curiosity.value() as f64;
                p.values[4] = self.learning.color.value() as f64;
                p.values[5] = self.learning.feedback.value() as f64;
                p.values[6] = self.learning.speed.value() as f64;
                p.values[7] = self.learning.lag.value() as f64;
                p.values[8] = self.learning.mode.value() as f64;
                p.values[9] = self.learning.width.value() as f64;
                p.values[10] = self.learning.detune.value() as f64;
                p.values[11] = self.learning.phase.value() as f64;
                p.values[12] = self.learning.level.value() as f64;
                p.values[13] = self.learning.learn.value() as f64;
                p.values[14] = self.learning.explore.value() as f64;
                p.values[15] = self.learning.freeze.value() as f64;
            }
            Engine::Contact => {
                p.values[0] = self.contact.depth.value() as f64;
                p.values[1] = self.contact.pressure.value() as f64;
                p.values[2] = self.contact.wear.value() as f64;
                p.values[3] = self.contact.voltage.value() as f64;
                p.values[4] = self.contact.resonance.value() as f64;
                p.values[5] = self.contact.motion.value() as f64;
                p.values[6] = self.contact.rate.value() as f64;
                p.values[7] = self.contact.tone.value() as f64;
                p.values[8] = self.contact.release.value() as f64;
                p.values[9] = self.contact.space.value() as f64;
                p.values[10] = self.contact.level.value() as f64;
                p.values[11] = self.contact.material.value() as f64;
                p.values[12] = self.contact.drone.value() as f64;
            }
            Engine::Garden => {
                p.values[0] = self.garden.pitch.value() as f64;
                p.values[1] = self.garden.spread.value() as f64;
                p.values[2] = self.garden.memory.value() as f64;
                p.values[3] = self.garden.coupling.value() as f64;
                p.values[4] = self.garden.select.value() as f64;
                p.values[5] = self.garden.color.value() as f64;
                p.values[6] = self.garden.motion.value() as f64;
                p.values[7] = self.garden.width.value() as f64;
                p.values[8] = self.garden.detune.value() as f64;
                p.values[9] = self.garden.phase.value() as f64;
                p.values[10] = self.garden.level.value() as f64;
                p.values[11] = self.garden.drone.value() as f64;
                p.values[12] = self.garden.evolve.value() as f64;
                p.values[13] = self.garden.mode.value() as f64;
            }
            Engine::Prism => {
                p.values[0] = self.prism.pitch.value() as f64;
                p.values[1] = self.prism.context.value() as f64;
                p.values[2] = self.prism.focus.value() as f64;
                p.values[3] = self.prism.depth.value() as f64;
                p.values[4] = self.prism.feedback.value() as f64;
                p.values[5] = self.prism.color.value() as f64;
                p.values[6] = self.prism.motion.value() as f64;
                p.values[7] = self.prism.width.value() as f64;
                p.values[8] = self.prism.detune.value() as f64;
                p.values[9] = self.prism.phase.value() as f64;
                p.values[10] = self.prism.decay.value() as f64;
                p.values[11] = self.prism.level.value() as f64;
                p.values[12] = self.prism.head0.value() as f64;
                p.values[13] = self.prism.head1.value() as f64;
                p.values[14] = self.prism.head2.value() as f64;
                p.values[15] = self.prism.head3.value() as f64;
                p.values[16] = self.prism.hold.value() as f64;
                p.values[17] = self.prism.evolve.value() as f64;
                p.values[18] = self.prism.drone.value() as f64;
                p.values[19] = self.prism.mode.value() as f64;
            }
            Engine::Loom => {
                p.values[0] = self.loom.pitch.value() as f64;
                p.values[1] = self.loom.bottleneck.value() as f64;
                p.values[2] = self.loom.skip.value() as f64;
                p.values[3] = self.loom.color.value() as f64;
                p.values[4] = self.loom.feedback.value() as f64;
                p.values[5] = self.loom.rate.value() as f64;
                p.values[6] = self.loom.fine.value() as f64;
                p.values[7] = self.loom.middle.value() as f64;
                p.values[8] = self.loom.coarse.value() as f64;
                p.values[9] = self.loom.detail.value() as f64;
                p.values[10] = self.loom.motion.value() as f64;
                p.values[11] = self.loom.width.value() as f64;
                p.values[12] = self.loom.detune.value() as f64;
                p.values[13] = self.loom.phase.value() as f64;
                p.values[14] = self.loom.decay.value() as f64;
                p.values[15] = self.loom.level.value() as f64;
                p.values[16] = self.loom.mode.value() as f64;
                p.values[17] = self.loom.freeze.value() as f64;
                p.values[18] = self.loom.drone.value() as f64;
            }
            _ => {}
        }
        p
    }
}
