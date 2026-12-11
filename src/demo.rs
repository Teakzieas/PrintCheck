//! A scripted fly-through of the print window, for recording a showcase.
//! Started with `--view <folder> --demo [full|alert]`. It only moves the
//! camera, the sliders and the scroll position; everything shown is the real
//! analysis of the file.

/// Writes the frames of a demo to a video file. The window hands over its own
/// picture frame by frame, so nothing else on the screen is ever captured.
pub struct Recorder {
    out: std::path::PathBuf,
    child: Option<std::process::Child>,
    pub frames: u32,
    size: [usize; 2],
    finished: bool,
}

pub const FPS: f32 = 30.0;

impl Recorder {
    pub fn new(out: std::path::PathBuf) -> Recorder {
        Recorder { out, child: None, frames: 0, size: [0, 0], finished: false }
    }

    /// Adds one frame (straight RGBA, row by row).
    pub fn push(&mut self, size: [usize; 2], rgba: &[u8]) {
        use std::io::Write;
        // Only full-size frames count; the first ones can arrive before the window has its final size.
        // A late frame after the file was closed must not start a new one.
        if self.finished || size != [1920, 1080] {
            return;
        }
        if self.child.is_none() {
            let ffmpeg = std::env::var("PRINTCHECK_FFMPEG").unwrap_or_else(|_| "ffmpeg".into());
            let mut cmd = std::process::Command::new(ffmpeg);
            cmd.args(["-y", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", "rgba"])
                .args(["-s", &format!("{}x{}", size[0], size[1]), "-r", "30", "-i", "-"])
                .args(["-vf", "pad=ceil(iw/2)*2:ceil(ih/2)*2", "-c:v", "libx264", "-preset", "ultrafast", "-crf", "10", "-pix_fmt", "yuv420p"])
                .arg(&self.out)
                .stdin(std::process::Stdio::piped());
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x0800_0000);
            }
            self.child = cmd.spawn().ok();
            self.size = size;
        }
        if size != self.size {
            return;
        }
        if let Some(stdin) = self.child.as_mut().and_then(|c| c.stdin.as_mut()) {
            if stdin.write_all(rgba).is_ok() {
                self.frames += 1;
            }
        }
    }

    pub fn finish(&mut self) {
        self.finished = true;
        if let Some(mut c) = self.child.take() {
            drop(c.stdin.take());
            let _ = c.wait();
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Script {
    /// The whole tour: model, cut, overhang slider, map, chart, table, checklist.
    Full,
    /// A short one for a file with a mistake: the warning, the model, the checklist.
    Alert,
}

impl Script {
    pub fn parse(s: &str) -> Script {
        if s.eq_ignore_ascii_case("alert") {
            Script::Alert
        } else {
            Script::Full
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Pose {
    pub yaw: f32,
    pub pitch: f32,
    pub zoom: f32,
    /// 0..1 of the layer count.
    pub cut: f32,
    pub three_d: bool,
    pub show_overhang: bool,
    pub overhang_deg: u8,
    /// Which card is at the top of the page: 0 model, 1 cooling, 2 filament changes, 3 checklist. Fractions blend.
    pub section: f32,
    pub ticks: usize,
    pub time_axis: bool,
    pub done: bool,
}

const HOME_YAW: f32 = std::f32::consts::FRAC_PI_4;
const HOME_PITCH: f32 = 0.9553;

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// 0 before `a`, 1 after `b`, eased in between.
fn ramp(t: f32, a: f32, b: f32) -> f32 {
    smooth((t - a) / (b - a))
}

fn lerp(a: f32, b: f32, k: f32) -> f32 {
    a + (b - a) * k
}

pub fn pose(script: Script, t: f32) -> Pose {
    let tau = std::f32::consts::TAU;
    match script {
        Script::Full => {
            let spin = ramp(t, 0.8, 6.0);
            let wobble = (spin * std::f32::consts::PI).sin();
            let cut_down = ramp(t, 6.3, 7.6);
            let cut_up = ramp(t, 8.0, 9.2);
            let over = ramp(t, 9.8, 12.6);
            let settle = ramp(t, 12.8, 13.4);
            let deg = lerp(lerp(90.0, 32.0, over), 45.0, settle);
            let top_down = t >= 13.8 && t < 15.6;
            let section = ramp(t, 15.8, 16.8) + ramp(t, 20.2, 21.1) + ramp(t, 23.6, 24.5) - 3.0 * ramp(t, 28.2, 29.2);
            let ticks = if t < 24.9 { 0 } else { ((t - 24.9) / 0.42) as usize + 1 };
            Pose {
                yaw: HOME_YAW + spin * tau,
                pitch: HOME_PITCH - 0.42 * wobble + 0.25 * ramp(t, 9.6, 10.6) * (1.0 - ramp(t, 12.8, 13.6)),
                zoom: 1.5 + 0.35 * wobble,
                cut: 1.0 - 0.68 * cut_down + 0.68 * cut_up,
                three_d: !top_down,
                show_overhang: t >= 9.6 && !top_down,
                overhang_deg: deg.round() as u8,
                section,
                ticks,
                time_axis: t >= 18.4 && t < 20.2,
                done: t > 30.0,
            }
        }
        Script::Alert => {
            let spin = ramp(t, 1.6, 6.6);
            let wobble = (spin * std::f32::consts::PI).sin();
            Pose {
                yaw: HOME_YAW + spin * tau,
                pitch: HOME_PITCH + 0.5 * wobble,
                zoom: 1.5 + 0.3 * wobble,
                cut: 1.0,
                three_d: true,
                show_overhang: t >= 3.0,
                overhang_deg: 45,
                section: 3.0 * ramp(t, 7.0, 8.2),
                ticks: 0,
                time_axis: false,
                done: t > 11.0,
            }
        }
    }
}
