use super::{Action, Compressor, FourierOsc, Lowpass, Patch, View};
use std::f64::consts::{PI, TAU};
#[derive(Clone, Copy, Debug)]
pub struct Segment {
    pub x: f64,
    pub y: f64,
    pub u: f64,
    pub v: f64,
    pub w: f64,
}
struct Sfc([u32; 4]);
impl Sfc {
    fn next(&mut self) -> f64 {
        let [a, b, c, d] = self.0;
        let t = a.wrapping_add(b).wrapping_add(d);
        let cc = c.rotate_left(21);
        self.0 = [
            b ^ (b >> 9),
            c.wrapping_add(c << 3),
            cc.wrapping_add(t),
            d.wrapping_add(1),
        ];
        t as f64 / 4294967296.
    }
}
fn add(arm: &mut Vec<Segment>, x: f64, y: f64, mut u: f64, mut v: f64, w: f64) {
    let wedge = (PI / 6.).tan();
    let mut t = 1f64;
    for sign in [-1., 1.] {
        let p = sign * y - wedge * x;
        let q = sign * v - wedge * u;
        if p > 1e-7 {
            return;
        }
        if q > 0. && q > p {
            t = t.min(-p / (q - p));
        }
    }
    u = x + (u - x) * t;
    v = y + (v - y) * t;
    if (u - x).hypot(v - y) > 0.004 {
        arm.push(Segment { x, y, u, v, w });
    }
}
pub fn geometry(seed: [u32; 4]) -> Vec<Segment> {
    let mut r = Sfc(seed);
    for _ in 0..20 {
        r.next();
    }
    let root = 0.065 + r.next() * 0.11;
    let width = 0.012 + r.next() * 0.017;
    let count = 4 + (r.next() * 7.).floor() as usize;
    let spread = 0.22 + r.next() * 0.43;
    let exponent = 0.55 + r.next() * 1.8;
    let twiggy = r.next();
    let rim = r.next();
    let tilt = PI / 3.;
    let mut arm = vec![];
    add(&mut arm, root * 0.65, 0., 1., 0., width);
    for j in 0..count {
        let x = root + 0.06 + (0.87 - root) * (j as f64 + 0.25 + r.next() * 0.5) / count as f64;
        let len = (x * 0.91).min(spread * (PI * x).sin().powf(exponent) * (0.45 + r.next() * 0.95));
        let twigs = (1. + twiggy * 4. + r.next() * 2.).floor() as usize;
        let bw = width * (0.38 + r.next() * 0.25);
        let twig_data: Vec<_> = (0..twigs)
            .map(|n| {
                (
                    (n as f64 + 0.4 + r.next() * 0.35) / (twigs as f64 + 0.5),
                    0.06 + r.next() * 0.29,
                )
            })
            .collect();
        for sign in [-1., 1.] {
            let u = x + len * 0.5;
            let v = sign * len * tilt.sin();
            add(&mut arm, x, 0., u, v, bw);
            for &(at, length) in &twig_data {
                let tx = x + len * 0.5 * at;
                let ty = v * at;
                let tl = len * length * (1. - 0.55 * at);
                add(&mut arm, tx, ty, tx + tl, ty, bw * 0.58);
                if twiggy > 0.45 {
                    add(
                        &mut arm,
                        tx,
                        ty,
                        tx - tl * 0.42,
                        ty + sign * tl * 0.727,
                        bw * 0.48,
                    );
                }
            }
            if rim > 0.64 {
                let tx = x + len * 0.34;
                let ty = v * 0.68;
                add(&mut arm, tx, ty, u, v * 0.4, bw * 0.5);
            }
        }
    }
    let mut all = vec![];
    for a in 0..6 {
        let theta = a as f64 * PI / 3. - PI / 2.;
        let (c, s) = (theta.cos(), theta.sin());
        for q in &arm {
            all.push(Segment {
                x: q.x * c - q.y * s,
                y: q.x * s + q.y * c,
                u: q.u * c - q.v * s,
                v: q.u * s + q.v * c,
                w: q.w,
            });
        }
        let t = theta + PI / 3.;
        all.push(Segment {
            x: root * c,
            y: root * s,
            u: root * t.cos(),
            v: root * t.sin(),
            w: width * 0.7,
        });
    }
    let radius = all
        .iter()
        .map(|q| (q.x.hypot(q.y) + q.w / 2.).max(q.u.hypot(q.v) + q.w / 2.))
        .fold(0., f64::max);
    for q in &mut all {
        q.x /= radius;
        q.y /= radius;
        q.u /= radius;
        q.v /= radius;
        q.w /= radius;
    }
    all
}
#[cfg(any(target_os = "macos", target_os = "ios"))]
fn raster(segments: &[Segment], angle: f64) -> Vec<u8> {
    use std::ffi::c_void;
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGColorSpaceCreateDeviceRGB() -> *mut c_void;
        fn CGColorSpaceRelease(s: *mut c_void);
        fn CGBitmapContextCreate(
            data: *mut c_void,
            w: usize,
            h: usize,
            bits: usize,
            row: usize,
            space: *mut c_void,
            info: u32,
        ) -> *mut c_void;
        fn CGContextRelease(c: *mut c_void);
        fn CGContextSetRGBStrokeColor(c: *mut c_void, r: f64, g: f64, b: f64, a: f64);
        fn CGContextSetLineCap(c: *mut c_void, cap: i32);
        fn CGContextSetLineWidth(c: *mut c_void, w: f64);
        fn CGContextBeginPath(c: *mut c_void);
        fn CGContextMoveToPoint(c: *mut c_void, x: f64, y: f64);
        fn CGContextAddLineToPoint(c: *mut c_void, x: f64, y: f64);
        fn CGContextStrokePath(c: *mut c_void);
    }
    let mut data = vec![0u8; 512 * 512 * 4];
    unsafe {
        let space = CGColorSpaceCreateDeviceRGB();
        let c = CGBitmapContextCreate(data.as_mut_ptr().cast(), 512, 512, 8, 512 * 4, space, 1);
        assert!(!c.is_null());
        CGContextSetRGBStrokeColor(c, 1., 1., 1., 1.);
        CGContextSetLineCap(c, 1);
        let (co, si) = ((angle * PI / 180.).cos(), (angle * PI / 180.).sin());
        for q in segments {
            let point = |x, y| {
                (
                    256. + (x * co - y * si) * 512. * 0.44,
                    256. + (x * si + y * co) * 512. * 0.44,
                )
            };
            let (x, y) = point(q.x, q.y);
            let (u, v) = point(q.u, q.v);
            CGContextSetLineWidth(c, q.w * 512. * 0.44);
            CGContextBeginPath(c);
            CGContextMoveToPoint(c, x, y);
            CGContextAddLineToPoint(c, u, v);
            CGContextStrokePath(c);
        }
        CGContextRelease(c);
        CGColorSpaceRelease(space);
    }
    data.chunks_exact(4).map(|p| p[3]).collect()
}
#[cfg(not(any(target_os = "macos", target_os = "ios")))]
fn raster(_: &[Segment], _: f64) -> Vec<u8> {
    panic!("Snowflake rasterization requires macOS CoreGraphics")
}
pub fn projection(segments: &[Segment], angle: f64, mode: usize) -> Vec<f64> {
    let px = raster(segments, angle);
    let mut out = vec![0.; 512];
    for x in 0..512 {
        let (mut mass, mut lo, mut hi) = (0., 512i32, -1i32);
        for y in 0..512 {
            let a = px[y * 512 + x] as f64 / 255.;
            mass += a;
            if a > 0.06 {
                lo = lo.min(y as i32);
                hi = y as i32;
            }
        }
        out[x] = if mode == 1 {
            (hi - lo + 1).max(0) as f64
        } else {
            mass
        };
    }
    let mut sm: Vec<f64> = (0..512)
        .map(|i| {
            (out[(i + 510) % 512]
                + 4. * out[(i + 511) % 512]
                + 6. * out[i]
                + 4. * out[(i + 1) % 512]
                + out[(i + 2) % 512])
                / 16.
        })
        .collect();
    if mode == 2 {
        sm = (0..512)
            .map(|i| (sm[(i + 1) % 512] - sm[(i + 511) % 512]) * 0.5)
            .collect();
    }
    let mean = sm.iter().sum::<f64>() / 512.;
    let mut peak = 0f64;
    for x in &mut sm {
        *x -= mean;
        peak = peak.max(x.abs());
    }
    for x in &mut sm {
        *x /= peak.max(1e-9);
    }
    sm
}
// Reuse the original f32-rounded trigonometric basis when the motor scans.
// Initialization and bank reconstruction stay on the existing render worker.
fn basis()-> &'static [[f64;2]] {
    static BASIS:std::sync::OnceLock<Vec<[f64;2]>>=std::sync::OnceLock::new();
    BASIS.get_or_init(||(0..97*512).map(|i|{let a=TAU*(i/512) as f64*(i%512) as f64/512.;[a.cos() as f32 as f64,a.sin() as f32 as f64]}).collect())
}
pub fn fourier(samples: &[f64]) -> Vec<[f64; 2]> {
    let mut out = vec![[0.; 2]; 97];
    for k in 1..=96 {
        for j in 0..512 {
            let a=basis()[k*512+j];
            out[k][0] += samples[j] * a[0];
            out[k][1] += samples[j] * a[1];
        }
        for v in &mut out[k] {
            *v = (*v * 2. / 512.) as f32 as f64;
        }
    }
    out
}
fn soften(base: &[[f64; 2]], melt: f64) -> (Vec<[f64; 2]>, Vec<f64>) {
    let cutoff = 2.2 + 94. * (1. - melt / 100.).powi(2);
    let mut coeff = vec![[0.; 2]; 97];
    let mut display = vec![0f32; 512];
    for k in 1..=96 {
        let gain = (-0.5 * (k as f64 / cutoff).powi(2)).exp();
        coeff[k] = [
            (base[k][0] * gain) as f32 as f64,
            (base[k][1] * gain) as f32 as f64,
        ];
        for j in 0..512 {
            let a=basis()[k*512+j];
            display[j] = (display[j] as f64
                + coeff[k][0] * a[0]
                + coeff[k][1] * a[1]) as f32;
        }
    }
    let peak = display
        .iter()
        .map(|x| x.abs() as f64)
        .fold(0., f64::max)
        .max(1e-9);
    let scale = 0.95 / peak;
    for c in &mut coeff {
        for x in c {
            *x = (*x * scale) as f32 as f64;
        }
    }
    (
        coeff,
        display
            .iter()
            .map(|x| (*x as f64 * scale) as f32 as f64)
            .collect(),
    )
}
// A periodic angle dimension of the crystal spectrum. Cubic interpolation is
// evaluated for every audio sample, including across the sixfold seam.
const ANGLES:usize=60;
type Spectrum=[[f64;2];97];
struct RotationBank { spectra:Vec<Spectrum> }
impl RotationBank {
 fn sample(&self,angle:f64,out:&mut Spectrum){
  let at=angle.rem_euclid(60.)/60.*ANGLES as f64;let i=at.floor() as usize;let t=at-i as f64;
  let frames=[(i+ANGLES-1)%ANGLES,i,(i+1)%ANGLES,(i+2)%ANGLES];
  for k in 0..97 {for c in 0..2 {let [a,b,d,e]=frames.map(|j|self.spectra[j][k][c]);out[k][c]=b+0.5*t*(d-a+t*(2.*a-5.*b+4.*d-e+t*(3.*(b-d)+e-a)));}}
 }
}
struct Rotation {ready:std::sync::OnceLock<RotationBank>}
fn rotation(seed:[u32;4],mode:usize,melt:f64)->std::sync::Arc<Rotation>{
 use std::sync::{Arc,Mutex,OnceLock,mpsc};
 type Job=(Arc<Rotation>,[u32;4],usize,f64);
 static WORKER:OnceLock<mpsc::Sender<Job>>=OnceLock::new();
 static CACHE:Mutex<Vec<([u32;4],usize,u64,Arc<Rotation>)>>=Mutex::new(Vec::new());
 let worker=WORKER.get_or_init(||{let(tx,rx)=mpsc::channel::<Job>();std::thread::Builder::new().name("Snowflake rotation banks".into()).spawn(move||{
  while let Ok((target,seed,mode,melt))=rx.recv(){
   if Arc::strong_count(&target)==1 {continue;}
   let g=geometry(seed);let mut spectra=Vec::with_capacity(ANGLES);
   for i in 0..ANGLES {if Arc::strong_count(&target)==1{break;}let coeff=soften(&fourier(&projection(&g,i as f64*60./ANGLES as f64,mode)),melt).0;let mut frame=[[0.;2];97];frame.copy_from_slice(&coeff);spectra.push(frame);}
   if spectra.len()==ANGLES {let _=target.ready.set(RotationBank{spectra});}
  }
 }).expect("Snowflake bank worker");tx});
 let mut cache=CACHE.lock().unwrap();
 if let Some((_,_,_,bank))=cache.iter().find(|(s,m,v,_)|*s==seed&&*m==mode&&*v==melt.to_bits()){return bank.clone();}
 cache.retain(|(s,_,_,_)|*s!=seed);
 let bank=Arc::new(Rotation{ready:OnceLock::new()});
 if worker.send((bank.clone(),seed,mode,melt)).is_ok(){if cache.len()>=32{cache.remove(0);}cache.push((seed,mode,melt.to_bits(),bank.clone()));}
 bank
}
struct Voice {
    crystal: Option<( [u32;4], Vec<Segment> )>,
    wave:Vec<f64>,
    rotation:Option<std::sync::Arc<Rotation>>,
    phase:f64,
    rotation_mix:f64,
    midi: u8,
    hz: f64,
    osc: FourierOsc,
    old: Vec<[f64; 2]>,
    coeff: Vec<[f64; 2]>,
    fade: usize,
    env: f64,
    age: f64,
    release: Option<(f64, f64, f64)>,
    preview: bool,
    stolen: bool,
}
pub struct Snow {
    motor_phase: f64,
    rotation:Option<std::sync::Arc<Rotation>>,
    sr: f64,
    patch: Patch,
    pub segments: Vec<Segment>,
    base: Vec<[f64; 2]>,
    coeff: Vec<[f64; 2]>,
    wave: Vec<f64>,
    voices: Vec<Voice>,
    hold: bool,
    last: u8,
    hp: Lowpass,
    volume: f64,
    compressor: Compressor,
}
impl Snow {
    pub fn new(sr: f64) -> Self {
        let p = Patch::new(super::Engine::Snow);
        let segments = geometry(p.seed);
        let base = fourier(&projection(&segments, p.values[1], p.values[0] as usize));
        let (coeff, wave) = soften(&base, p.values[2]);
        Self {
            sr,
            motor_phase: 0.,
            rotation:None,
            patch: p,
            segments,
            base,
            coeff,
            wave,
            voices: vec![],
            hold: false,
            last: 48,
            hp: Lowpass::highpass(20., 0.707, sr),
            volume: 0.32,
            compressor: Compressor::new(sr, -3., 12., 3., 0.002, 0.12),
        }
    }
    pub(super) fn motor_phase(&self)->f64{self.motor_phase}
    pub(super) fn inherit_motor(&mut self,phase:f64){self.motor_phase=phase.rem_euclid(360.);}
    pub(super) fn advance_motor(&mut self,frames:usize){if self.patch.values[7]>=0.5 {self.motor_phase=(self.motor_phase+self.patch.values[8]*frames as f64/self.sr).rem_euclid(360.);}}
    fn scan_angle(&self, p: Patch) -> f64 { (p.values[1]+self.motor_phase).rem_euclid(360.) }
    fn rebuild(&mut self,p:Patch) {
        let angle=self.scan_angle(p);
        self.base=fourier(&projection(&self.segments,angle,p.values[0] as usize));
        let (c,w)=soften(&self.base,p.values[2]);self.coeff=c;self.wave=w;
        for v in &mut self.voices {
            if v.release.is_some() && p.values[7]<0.5 {continue;}
            let (next,wave)=if let Some((_,segments))=&v.crystal {soften(&fourier(&projection(segments,angle,p.values[0] as usize)),p.values[2])}else{(self.coeff.clone(),self.wave.clone())};
            v.wave=wave;
            // Preserve the current interpolation when automation arrives mid-fade.
            let blend=if v.fade>0 {1.-v.fade as f64/(0.045*self.sr)}else{1.};
            for k in 0..97 {for c in 0..2 {v.old[k][c]=v.old[k][c]*(1.-blend)+v.coeff[k][c]*blend;}}
            v.coeff=next;v.fade=(0.045*self.sr).round().max(1.) as usize;
        }
    }
    pub fn configure(&mut self,p:Patch) {
        let shape=p.seed!=self.patch.seed;
        if shape {self.segments=geometry(p.seed);}
        if shape || p.values[..3]!=self.patch.values[..3] {self.rebuild(p);}
        let bank_changed=shape||p.values[0]!=self.patch.values[0]||p.values[2]!=self.patch.values[2];
        if p.values[7]>=0.5 && (self.rotation.is_none()||bank_changed){self.rotation=Some(rotation(p.seed,p.values[0] as usize,p.values[2]));}
        for v in &mut self.voices {if p.values[7]>=0.5&&(v.rotation.is_none()||bank_changed){v.rotation=if let Some((seed,_))=&v.crystal{Some(rotation(*seed,p.values[0] as usize,p.values[2]))}else{self.rotation.clone()};v.rotation_mix=0.;}}

        self.patch=p;
    }
    fn note(&mut self, n: u8, preview: bool) {
        if self.voices.iter().filter(|v| !v.stolen).count() >= 6 {
            if let Some(v) = self.voices.iter_mut().find(|v| !v.stolen) {
                v.stolen = true;
                v.release = Some((v.age, 0.02, v.env));
            }
        }
        let hz = 440. * 2f64.powf((n as f64 - 69.) / 12.);
        let crystal=if self.patch.values[9]>=0.5 {
            // Monotonic birth nonce also distinguishes recycled polyphonic Racks.
            static BIRTH: std::sync::atomic::AtomicU64=std::sync::atomic::AtomicU64::new(1);
            let nonce=BIRTH.fetch_add(1,std::sync::atomic::Ordering::Relaxed);
            let mut rng=Sfc([self.patch.seed[0]^(nonce as u32),self.patch.seed[1]^((nonce>>32) as u32),self.patch.seed[2],self.patch.seed[3]]);
            for _ in 0..20 {rng.next();}
            let seed=std::array::from_fn(|_|(rng.next()*4294967296.) as u32);
            Some((seed,geometry(seed)))
        }else{None};
        let (coeff,wave)=crystal.as_ref().map(|(_,g)|soften(&fourier(&projection(g,self.scan_angle(self.patch),self.patch.values[0] as usize)),self.patch.values[2])).unwrap_or_else(||(self.coeff.clone(),self.wave.clone()));
        let rotation=if self.patch.values[7]>=0.5 {if let Some((seed,_))=&crystal{Some(rotation(*seed,self.patch.values[0] as usize,self.patch.values[2]))}else{self.rotation.clone()}}else{None};
        let mut coeff=coeff;let ready=rotation.as_ref().and_then(|r|r.ready.get());
        if let Some(bank)=ready {let mut frame=[[0.;2];97];bank.sample(if self.patch.values[10]>=0.5{self.scan_angle(self.patch)}else{self.patch.values[1]},&mut frame);coeff=frame.to_vec();}
        let rotation_mix=if ready.is_some(){1.}else{0.};
        self.voices.push(Voice {
            midi: n,
            hz,
            osc: FourierOsc::new(96, hz),
            rotation,
            phase:0.,rotation_mix,
            crystal,
            wave,
            old: coeff.clone(),
            coeff,
            fade: 0,
            env: 0.,
            age: 0.,
            release: None,
            preview,
            stolen: false,
        });
        self.last = n;
    }
    pub fn action(&mut self, a: Action, p: Patch) {
        match a {
            Action::Note(n, true, _) => {
                if self.hold {
                    if let Some(v) = self.voices.iter_mut().find(|v| v.release.is_none()) {
                        v.midi = n;
                    } else {
                        self.note(n, false);
                    }
                } else {
                    self.note(n, false);
                }
                self.last = n;
            }
            Action::Note(n, false, _) => {
                if !self.hold {
                    for v in &mut self.voices {
                        if v.midi == n && v.release.is_none() {
                            v.release = Some((v.age, p.values[4], v.env));
                        }
                    }
                }
            }
            Action::Hold(h) => {
                self.hold = h;
                if h {
                    self.note(self.last, false);
                } else {
                    for v in &mut self.voices {
                        if v.release.is_none() {
                            v.release = Some((v.age, p.values[4], v.env));
                        }
                    }
                }
            }
            Action::Trigger(_) => self.note(self.last, true),
            Action::Reset => {
                self.voices.clear();
            }
            _ => {}
        }
    }
    pub fn sample(&mut self, p: Patch) -> [f64; 2] {
        let q = p.values;
        self.advance_motor(1);
        let angle=self.scan_angle(p);
        let mut mono = 0.;
        for v in &mut self.voices {
            v.age += 1. / self.sr;
            if v.preview && v.age >= 0.85f64.max(q[3] + 0.15) && v.release.is_none() {
                v.release = Some((v.age, q[4], v.env));
            }
            v.env = if let Some((start, duration, from)) = v.release {
                from * (1. - (v.age - start) / duration).clamp(0., 1.)
            } else {
                0.24 * (v.age / q[3]).min(1.)
            };
            let hz = 440. * 2f64.powf((v.midi as f64 - 69.) / 12.);
            v.hz += (hz - v.hz) * (1. - (-1. / (0.008 * self.sr)).exp());
            let mut mixed = [[0.; 2]; 97];
            let blend = if v.fade > 0 {
                1. - v.fade as f64 / (0.045 * self.sr)
            } else {
                1.
            };
            for k in 0..97 {
                for c in 0..2 {
                    mixed[k][c] = v.old[k][c] * (1. - blend) + v.coeff[k][c] * blend;
                }
            }
            if q[7]>=0.5 {v.phase=(v.phase+q[8]/self.sr).rem_euclid(360.);}
            let scan=if q[10]>=0.5 {angle}else{(q[1]+v.phase).rem_euclid(360.)};
            if let Some(bank)=v.rotation.as_ref().and_then(|r|r.ready.get()) {
                let mut rotating=[[0.;2];97];bank.sample(scan,&mut rotating);
                v.rotation_mix=(v.rotation_mix+1./(0.02*self.sr)).min(1.);
                for k in 0..97 {for c in 0..2 {mixed[k][c]+=(rotating[k][c]-mixed[k][c])*v.rotation_mix;}}
            }
            mono += v.osc.sample(&mixed, v.hz, self.sr) * v.env;
            if v.fade > 0 {
                v.fade -= 1;
            }
        }
        self.voices.retain(|v| {
            v.release
                .map(|(s, d, _)| v.age < s + d + 0.02)
                .unwrap_or(true)
        });
        let dry = self.hp.sample(mono);
        self.volume += (q[6] / 100. * 0.5 - self.volume) * (1. - (-1. / (0.025 * self.sr)).exp());
        let x = dry * self.volume;
        let x = self.compressor.sample(x);
        [x, x]
    }
    pub fn view(&self) -> View {
        let crystal=self.voices.iter().rev().find_map(|v|v.crystal.as_ref());
        let segments=crystal.map(|(_,g)|g.as_slice()).unwrap_or(&self.segments);
        let seed=crystal.map(|(s,_)|*s).unwrap_or(self.patch.seed);
        let angle=if self.patch.values[10]>=0.5{self.scan_angle(self.patch)}else{self.voices.last().map(|v|(self.patch.values[1]+v.phase).rem_euclid(360.)).unwrap_or(self.scan_angle(self.patch))};
        let mut wave=self.voices.last().map(|v|v.wave.clone()).unwrap_or_else(||self.wave.clone());
        if let Some(bank)=self.voices.last().and_then(|v|v.rotation.as_ref()).or(self.rotation.as_ref()).and_then(|r|r.ready.get()) {
            let mut coeff=[[0.;2];97];bank.sample(angle,&mut coeff);
            for j in 0..512 {wave[j]=(1..97).map(|k|{let a=basis()[k*512+j];coeff[k][0]*a[0]+coeff[k][1]*a[1]}).sum();}
        }
        View {
            a: wave,
            b: vec![if self.patch.values[10]>=0.5{self.scan_angle(self.patch)}else{self.voices.last().map(|v|(self.patch.values[1]+v.phase).rem_euclid(360.)).unwrap_or(self.scan_angle(self.patch))}],
            lines: segments.iter().map(|q| [q.x, q.y, q.u, q.v]).collect(),
            info: format!(
                "{} crystal segments · {} voices · shape {:08x}{:08x}{:08x}{:08x}",
                self.segments.len(),
                self.voices.len(),
                seed[0],seed[1],seed[2],seed[3]
            ),
            ..View::default()
        }
    }
}

#[cfg(test)]
mod tests {
 use super::*;
 #[test] fn angular_interpolation_is_continuous_and_periodic_at_the_seam(){
  let bank=RotationBank{spectra:(0..ANGLES).map(|i|{let mut s=[[0.;2];97];s[1]=[(TAU*i as f64/ANGLES as f64).cos(),(TAU*i as f64/ANGLES as f64).sin()];s}).collect()};
  let read=|a|{let mut s=[[0.;2];97];bank.sample(a,&mut s);s[1]};
  assert_ne!(read(17.),read(17.001));assert_ne!(read(17.001),read(17.002));
  for angle in [-360.,-0.001,0.,17.123,59.999,60.,360.] {let a=read(angle);let b=read(angle+60.);for c in 0..2{assert!((a[c]-b[c]).abs()<1e-10);}}
  let left=read(-0.0001);let zero=read(0.);let right=read(0.0001);
  for c in 0..2 {assert!((zero[c]-left[c]-(right[c]-zero[c])).abs()<1e-8);}
 }
 #[test] fn prepared_rotation_bank_matches_the_crystal_and_drives_audio(){
  let mut p=Patch::new(super::super::Engine::Snow);p.values[7]=1.;p.values[8]=360.;
  let bank=rotation(p.seed,p.values[0] as usize,p.values[2]);let deadline=std::time::Instant::now()+std::time::Duration::from_secs(15);
  while bank.ready.get().is_none(){assert!(std::time::Instant::now()<deadline,"rotation bank did not finish");std::thread::sleep(std::time::Duration::from_millis(2));}
  let mut actual=[[0.;2];97];bank.ready.get().unwrap().sample(0.,&mut actual);
  let expected=soften(&fourier(&projection(&geometry(p.seed),0.,p.values[0] as usize)),p.values[2]).0;assert_eq!(actual.as_slice(),expected.as_slice());
  let mut rotating=Snow::new(8000.);let mut frozen=Snow::new(8000.);rotating.configure(p);rotating.note(60,false);
  let mut still=p;still.values[8]=0.;frozen.configure(still);frozen.note(60,false);
  assert_eq!(rotating.voices[0].rotation_mix,1.);
  let mut difference=0.;for _ in 0..1000{let a=rotating.sample(p)[0];let b=frozen.sample(still)[0];assert!(a.is_finite()&&b.is_finite());difference+=(a-b).abs();}assert!(difference>0.01);
 }
 #[test] fn old_echo_parameter_has_no_effect_on_dry_snowflake_audio(){
  let mut a=Snow::new(8000.);let mut b=Snow::new(8000.);let mut pa=a.patch;let mut pb=pa;pa.values[5]=0.;pb.values[5]=100.;a.configure(pa);b.configure(pb);a.note(60,false);b.note(60,false);
  for _ in 0..4000 {assert_eq!(a.sample(pa),b.sample(pb));}
 }
 #[test] fn motor_moves_without_retrigger_and_stops_when_disabled(){
  let mut s=Snow::new(8000.);let mut p=s.patch;p.values[7]=1.;p.values[8]=-60.;s.configure(p);s.note(60,false);let initial=s.voices[0].phase;
  for _ in 0..400 {assert!(s.sample(p).iter().all(|x|x.is_finite()));}
  assert!((s.scan_angle(p)-14.).abs()<1e-8);assert_ne!(initial,s.voices[0].phase);
  p.values[7]=0.;s.configure(p);let at=s.motor_phase;for _ in 0..400{s.sample(p);}assert_eq!(at,s.motor_phase);
 }
 #[test] fn random_births_keep_existing_voice_crystals_and_shared_mode_unchanged(){
  let mut s=Snow::new(8000.);let mut p=s.patch;s.note(60,false);s.note(64,false);assert!(s.voices.iter().all(|v|v.crystal.is_none()));assert_eq!(s.voices[0].coeff,s.voices[1].coeff);
  p.values[9]=1.;s.configure(p);s.note(67,false);let seed=s.voices[2].crystal.as_ref().unwrap().0;let coeff=s.voices[2].coeff.clone();s.note(72,false);
  assert_ne!(seed,s.voices[3].crystal.as_ref().unwrap().0);assert_eq!(coeff,s.voices[2].coeff);
  p.values[2]=40.;s.configure(p);assert_eq!(seed,s.voices[2].crystal.as_ref().unwrap().0);assert_ne!(s.voices[2].coeff,s.voices[3].coeff);
  s.action(Action::Reset,p);s.note(67,false);assert_ne!(seed,s.voices[0].crystal.as_ref().unwrap().0);
 }
}
