use super::{dft, Action, Mt, Patch, RateConverter, View};
use std::{
    collections::VecDeque,
    f64::consts::{PI, TAU},
};
const W: f64 = 260.;
const H: f64 = 154.;
const R: f64 = 4.6;
const WALL: f64 = 18.;
const DOOR: f64 = 6.65 * R;
const LEFT: f64 = 130. - DOOR / 2.;
const RIGHT: f64 = 130. + DOOR / 2.;
const POST_R: f64 = 0.20 * DOOR;
const N: usize = 100;
pub struct Crowd {
    rng: Mt,
    pub p: [[f64; 2]; N],
    v: [[f64; 2]; N],
    strain:[f64;N],
    strain_velocity:[f64;N],
    contact_angle:[f64;N],
    lane: [f64; N],
    phase: [f64; N],
    rate: [f64; N],
    pace: [f64; N],
    pub t: f64,
    pub total: u64,
    exits: VecDeque<f64>,
    pin: Vec<usize>,
    home: Vec<[f64; 2]>,
    rest: Vec<[f64; 2]>,
    hold: f64,
    cooldown: f64,
    pub path: Vec<usize>,
    pub trace: [f64; 256],
    pub mask: [bool; 256],
    pub wave: [f64; 256],
}
impl Crowd {
    pub fn new() -> Self {
        let mut rng = Mt::new(19);
        let mut rows = vec![];
        for row in 0..12 {
            let mut x = 1.4 * R;
            while x < W - 2. * R {
                rows.push([
                    x + (row % 2) as f64 * R,
                    WALL + 3. * R + row as f64 * 2.12 * R,
                ]);
                x += 2.2 * R;
            }
        }
        let mut perm: Vec<usize> = (0..rows.len()).collect();
        for i in (1..perm.len()).rev() {
            let j = rng.index(i + 1);
            perm.swap(i, j);
        }
        let mut p = [[0.; 2]; N];
        for i in 4..N {
            p[i] = rows[perm[i - 4]];
        }
        for i in 4..N {
            for j in 0..2 {
                p[i][j] += rng.uniform(-1.2, 1.2);
            }
        }
        for i in 0..4 {
            p[i] = [
                LEFT + 2.2 + (RIGHT - LEFT - 4.4) * i as f64 / 3.,
                WALL + [4.1, 8.35, 8.35, 4.1][i],
            ];
        }
        let lane = std::array::from_fn(|_| rng.uniform(-1., 1.));
        let phase = std::array::from_fn(|_| rng.uniform(0., TAU));
        let rate = std::array::from_fn(|_| rng.uniform(1.5, 3.5));
        let pace = std::array::from_fn(|_| rng.uniform(0.85, 1.15));
        let mut c = Self {
            rng,
            p,
            v: [[0.; 2]; N],
            strain:[0.;N],strain_velocity:[0.;N],contact_angle:[0.;N],
            lane,
            phase,
            rate,
            pace,
            t: 0.,
            total: 0,
            exits: VecDeque::new(),
            pin: vec![],
            home: vec![],
            rest: vec![],
            hold: 0.,
            cooldown: 0.,
            path: vec![],
            trace: [0.; 256],
            mask: [false; 256],
            wave: [0.; 256],
        };
        c.measure(1.);
        c
    }
    fn post(q: Patch) -> [f64; 2] {
        [
            130. + (q.values[2] - 0.5) * 3.2 * DOOR,
            WALL + POST_R + R * 0.35 + q.values[3] * 2.6 * DOOR,
        ]
    }
    fn contact_path(&self) -> Vec<usize> {
        let ids: Vec<usize> = (0..N)
            .filter(|&i| {
                (self.p[i][0] - 130.).abs() < DOOR * 0.5 + 2.1 * R
                    && self.p[i][1] > WALL - 0.9 * R
                    && self.p[i][1] < WALL + 5. * R
            })
            .collect();
        let mut parents = vec![usize::MAX; ids.len()];
        let mut queue = VecDeque::new();
        for (k, &i) in ids.iter().enumerate() {
            let dx=(self.p[i][0]-LEFT).max(0.);let dy=self.p[i][1]-WALL;let d=dx.hypot(dy);
            let radius=if self.strain[i]==0.{R}else{self.radius(i,dx/d.max(1e-7),dy/d.max(1e-7))};
            if d <= 1.25 * radius {
                parents[k] = k;
                queue.push_back(k);
            }
        }
        while let Some(k) = queue.pop_front() {
            let a = self.p[ids[k]];
            let dx=(RIGHT-a[0]).max(0.);let dy=a[1]-WALL;let d=dx.hypot(dy);let body=ids[k];
            let radius=if self.strain[body]==0.{R}else{self.radius(body,dx/d.max(1e-7),dy/d.max(1e-7))};
            if d<=1.25*radius {
                let mut path = vec![ids[k]];
                let mut j = k;
                while parents[j] != j {
                    j = parents[j];
                    path.push(ids[j]);
                }
                path.reverse();
                return path;
            }
            for j in 0..ids.len() {
                let b = self.p[ids[j]];
                let dx=a[0]-b[0];let dy=a[1]-b[1];let d=dx.hypot(dy).max(1e-7);
                let contact=if self.strain[ids[k]]==0.&&self.strain[ids[j]]==0.{2.18*R}else{1.09*(self.radius(ids[k],dx/d,dy/d)+self.radius(ids[j],dx/d,dy/d))};
                if parents[j] == usize::MAX
                    && dx*dx+dy*dy <= contact*contact
                {
                    parents[j] = k;
                    queue.push_back(j);
                }
            }
        }
        vec![]
    }
    fn walls(&mut self, q: Patch) {
        for i in 0..N {
            let rx=self.radius(i,1.,0.);let ry=self.radius(i,0.,1.);
            self.p[i][0]=self.p[i][0].clamp(rx,W-rx);self.p[i][1]=self.p[i][1].min(H+ry);
        }
        for (tip, left) in [(LEFT, true), (RIGHT, false)] {
            for i in 0..N {
                let mut point=self.p[i];let p=&mut point;
                let near_x = if left { p[0].min(tip) } else { p[0].max(tip) };
                let near_y = p[1].min(WALL);
                let dx = p[0] - near_x;
                let dy = p[1] - near_y;
                let d = dx.hypot(dy);
                let radius=self.radius(i,if d>1e-7{dx/d}else{1.},if d>1e-7{dy/d}else{0.});
                if d < 1e-7 {
                    if (p[0] - tip).abs() < WALL - p[1] {
                        p[0] = tip + if left { radius } else { -radius };
                    } else {
                        p[1] = WALL + radius;
                    }
                }
                let k = (radius - d).max(0.) / d.max(1e-7);
                p[0] += dx * k;
                p[1] += dy * k;
                self.p[i]=point;
            }
        }
        if q.values[1] > 0.5 {
            let post = Self::post(q);
            for i in 0..N {
                let mut point=self.p[i];let p=&mut point;
                let mut dx = p[0] - post[0];
                let dy = p[1] - post[1];
                let mut d = dx.hypot(dy);
                if d < 1e-7 {
                    dx = 1.;
                    d = 1.;
                }
                let k = (POST_R + self.radius(i,dx/d,dy/d) - d).max(0.) / d;
                p[0] += dx * k;
                p[1] += dy * k;
                self.p[i]=point;
            }
        }
    }
    fn radius(&self,i:usize,nx:f64,ny:f64)->f64 {
        if self.strain[i]==0. {return R;}
        let along=nx*self.contact_angle[i].cos()+ny*self.contact_angle[i].sin();
        let a=R*(1.-self.strain[i]);let b=R*(1.-0.35*self.strain[i]);
        1./(along*along/(a*a)+(1.-along*along).max(0.)/(b*b)).sqrt()
    }
    // Extra substeps keep faster crowds and spring contacts from tunneling.
    // With both new controls off, the original speed range takes the exact legacy path.
    pub fn step(&mut self,dt:f64,q:Patch) {
        let steps=((q.values[0]*(1.+3.*(q.values[6]/100.).clamp(0.,1.)*q.values[7].clamp(0.,1.))/2.5).ceil().max(1.) as usize).max(if q.values[6]>0.||q.values[7]>0.{2}else{1}).min(16);
        for _ in 0..steps {self.step_contact(dt/steps as f64,q);}
    }
    fn step_contact(&mut self, dt: f64, q: Patch) {

        self.t += dt;
        let old = self.p;
        let speed = q.values[0];
        let pace = 22. * speed*(1.+3.*(q.values[6]/100.).clamp(0.,1.)*q.values[7].clamp(0.,1.));
        let post = Self::post(q);
        let force=(q.values[6]/100.).clamp(0.,1.);
        let soft=q.values[7].clamp(0.,1.);
        let mut impulse=[[0.;2];N];
        if force>0. {
            for i in 0..N {for j in i+1..N {
                let dx=self.p[j][0]-self.p[i][0];let dy=self.p[j][1]-self.p[i][1];let d=dx.hypot(dy);
                let reach=(2.8-0.75*soft)*R;if d>=reach {continue;}
                let (nx,ny)=if d>1e-7 {(dx/d,dy/d)}else{(1.,0.)};
                let closing=((self.v[j][0]-self.v[i][0])*nx+(self.v[j][1]-self.v[i][1])*ny).min(0.);
                let proximity=(1.-d/reach).clamp(0.,1.);
                let push=force*(1800.*proximity*proximity*dt/(1.+soft*8.)-closing*(0.8-0.55*soft)*0.5);
                for (axis,n) in [nx,ny].into_iter().enumerate(){impulse[i][axis]-=n*push;impulse[j][axis]+=n*push;}
            }}
        }
        for i in 0..N {
            let dx = 130. + self.lane[i] * (DOOR * 0.5 - R) * 0.94 - self.p[i][0];
            let dy = (WALL - self.p[i][1] - 2. * R).min(-1.);
            let distance = dx.hypot(dy);
            let mut vx = dx / distance;
            let mut vy = dy / distance;
            if q.values[1] > 0.5 {
                let ahead = (post[0] - self.p[i][0]) * vx + (post[1] - self.p[i][1]) * vy;
                let lateral = (self.p[i][0] - post[0]) * (-vy) + (self.p[i][1] - post[1]) * vx;
                let avoid = (1. - lateral.abs() / (POST_R + 1.7 * R)).clamp(0., 1.)
                    * (1. - ahead / (6. * R)).clamp(0., 1.)
                    * if ahead > 0. { 1. } else { 0. };
                let side = if lateral >= 0. { 1. } else { -1. };
                let ox = vx;
                vx -= vy * side * avoid * 1.7;
                vy += ox * side * avoid * 1.7;
            }
            vx += 0.20 * (self.phase[i] + self.rate[i] * self.t * (0.4 + speed)).sin();
            self.v[i][0] += (vx * pace * self.pace[i] - self.v[i][0]) * (dt * 7.).min(1.);
            self.v[i][1] += (vy * pace * self.pace[i] - self.v[i][1]) * (dt * 7.).min(1.);
            self.v[i][0]+=impulse[i][0];self.v[i][1]+=impulse[i][1];
            self.p[i][0] += self.v[i][0] * dt;
            self.p[i][1] += self.v[i][1] * dt;
        }
        let mut pairs = vec![];
        for i in 0..N {
            for j in i + 1..N {
                if (self.p[i][0] - self.p[j][0]).abs() < R * 2.9
                    && (self.p[i][1] - self.p[j][1]).abs() < R * 2.9
                {
                    pairs.push((i, j));
                }
            }
        }
        if soft>0. || self.strain.iter().any(|s|*s!=0.) {
            let mut load=[0f64;N];let mut direction=[[0.;2];N];
            for &(i,j) in &pairs {
                let dx=self.p[j][0]-self.p[i][0];let dy=self.p[j][1]-self.p[i][1];let d=dx.hypot(dy);
                let pressure=((2.*R-d)/(2.*R)).clamp(0.,1.);
                if pressure<=0. {continue;}
                let angle=if d>1e-7{dy.atan2(dx)}else{0.};
                for k in [i,j] {load[k]=load[k].max((pressure*soft*(1.+4.*force)).min(0.62));direction[k][0]+=pressure*(2.*angle).cos();direction[k][1]+=pressure*(2.*angle).sin();}
            }
            // Pressure against the door jambs and post compresses bodies too;
            // crowd-crowd contact alone cannot make a narrow gap passable.
            if soft>0. {for i in 0..N {
                let p=self.p[i];
                let y=p[1].min(WALL);
                let contacts=[(p[0]-p[0].min(LEFT),p[1]-y,R),(p[0]-p[0].max(RIGHT),p[1]-y,R),(p[0]-post[0],p[1]-post[1],if q.values[1]>0.5 {POST_R+R}else{0.})];
                for (dx,dy,reach) in contacts {let d=dx.hypot(dy);let pressure=((reach-d)/R).clamp(0.,1.);if pressure>0. {load[i]=load[i].max((pressure*soft*(1.+4.*force)).min(0.62));let angle=dy.atan2(dx);direction[i][0]+=pressure*(2.*angle).cos();direction[i][1]+=pressure*(2.*angle).sin();}}
            }}
            let spring=260./(1.+4.*soft);let damping=2.*spring.sqrt()*(0.75-0.55*soft);
            for i in 0..N {
                if direction[i][0].hypot(direction[i][1])>1e-7 {let target=0.5*direction[i][1].atan2(direction[i][0]);let delta=(target-self.contact_angle[i]+PI*0.5).rem_euclid(PI)-PI*0.5;self.contact_angle[i]+=delta*(dt*18.).min(1.);}
                self.strain_velocity[i]+=(spring*(load[i]-self.strain[i])-damping*self.strain_velocity[i])*dt;
                self.strain[i]+=self.strain_velocity[i]*dt;
                if self.strain[i]< -0.12 {self.strain[i]=-0.12;self.strain_velocity[i]=self.strain_velocity[i].max(0.);}
                if self.strain[i]>0.65 {self.strain[i]=0.65;self.strain_velocity[i]=self.strain_velocity[i].min(0.);}
                if soft==0.&&self.strain[i].abs()<1e-6&&self.strain_velocity[i].abs()<1e-6{self.strain[i]=0.;self.strain_velocity[i]=0.;}
            }
        }
        for _ in 0..4 {
            let mut add = [[0.; 2]; N];
            let mut sub = [[0.; 2]; N];
            for &(i, j) in &pairs {
                let mut dx = self.p[j][0] - self.p[i][0];
                let dy = self.p[j][1] - self.p[i][1];
                if dx.hypot(dy)<1e-7&&(force>0.||soft>0.) {dx=1e-7;}
                let d = dx.hypot(dy).max(1e-7);
                let diameter=self.radius(i,dx/d,dy/d)+self.radius(j,dx/d,dy/d);
                let push = (diameter - d).max(0.) * 0.46 / d;
                for (axis, delta) in [dx, dy].iter().enumerate() {
                    add[j][axis] += delta * push;
                    sub[i][axis] += delta * push;
                }
            }
            for i in 0..N {
                for axis in 0..2 {
                    self.p[i][axis] += add[i][axis] - sub[i][axis];
                }
            }
            for (k, &i) in self.pin.iter().enumerate() {
                for axis in 0..2 {
                    self.p[i][axis] += 0.56*(1.-soft*(0.6+0.4*force)) * (self.home[k][axis] - self.p[i][axis]);
                }
            }
            self.walls(q);
        }
        for i in 0..N {
            for j in 0..2 {
                self.v[i][j] = ((self.p[i][j] - old[i][j]) / dt).clamp(-pace * 2.5-force*90., pace * 2.5+force*90.);
            }
        }
        self.cooldown = (self.cooldown - dt).max(0.);
        if !self.pin.is_empty() {
            let mut load = 0f64;
            for (k, &i) in self.pin.iter().enumerate() {
                let displacement = [
                    self.p[i][0] - self.home[k][0],
                    self.p[i][1] - self.home[k][1],
                ];
                load = load.max(displacement[0].hypot(displacement[1]));
                let compliance = (PI * ((self.rest[k][0] - LEFT) / DOOR).clamp(0., 1.)).sin();
                for axis in 0..2 {
                    self.home[k][axis] += dt
                        * compliance
                        * (22. * displacement[axis]
                            - 2. * (self.home[k][axis] - self.rest[k][axis]));
                }
            }
            self.hold -= dt * (0.72 + (7. * load / R).min(3.))*(1.+8.*soft*force);
            if q.values[1] > 0.5
                && self
                    .home
                    .iter()
                    .any(|p| (p[0] - post[0]).hypot(p[1] - post[1]) < POST_R + R)
            {
                self.hold = 0.;
            }
            if self.hold <= 0. {
                let k = *self
                    .pin
                    .iter()
                    .min_by(|&&a, &&b| {
                        (self.p[a][0] - 130.)
                            .abs()
                            .total_cmp(&(self.p[b][0] - 130.).abs())
                    })
                    .unwrap();
                self.v[k][1] -= 1.8 * pace;
                self.pin.clear();
                self.cooldown = self.rng.uniform(0.35, 1.05);
            }
        }
        for i in 0..N {
            if self.p[i][1] < -R {
                self.total += 1;
                self.exits.push_back(self.t);
                self.p[i] = [self.rng.uniform(2. * R, W - 2. * R), H + R];
                self.v[i] = [0.; 2];
                self.strain[i]=0.;self.strain_velocity[i]=0.;
                self.lane[i] = self.rng.uniform(-1., 1.);
            }
        }
        while self
            .exits
            .front()
            .map(|t| *t < self.t - 3.)
            .unwrap_or(false)
        {
            self.exits.pop_front();
        }
    }
    pub fn measure(&mut self, speed: f64) {
        self.path = if self.cooldown <= 0. {
            self.contact_path()
        } else {
            vec![]
        };
        if !self.path.is_empty() && self.pin.is_empty() && self.cooldown <= 0. {
            self.pin = self.path.clone();
            self.home = self.pin.iter().map(|&i| self.p[i]).collect();
            self.rest = self.home.clone();
            self.hold = self.rng.uniform(0.42, 1.5) * (0.65 + 0.4 * speed);
        }
        let mut y = [if self.path.is_empty() {
            f64::INFINITY
        } else {
            f64::NEG_INFINITY
        }; 256];
        if !self.path.is_empty() {
            let mut points = vec![[LEFT, WALL]];
            points.extend(self.path.iter().map(|&i| self.p[i]));
            points.push([RIGHT, WALL]);
            for pair in points.windows(2) {
                let a = pair[0];
                let b = pair[1];
                let dx = b[0] - a[0];
                if dx.abs() < 1e-6 {
                    continue;
                }
                for i in 0..256 {
                    let scan = LEFT + i as f64 * DOOR / 256.;
                    let t = (scan - a[0]) / dx;
                    if (-1e-6..=1.000001).contains(&t) {
                        y[i] = y[i].max(a[1] + t * (b[1] - a[1]));
                    }
                }
            }
        } else {
            for (body,p) in self.p.iter().enumerate() {
                if (p[0] - 130.).abs() >= DOOR / 2. + R
                    || p[1] < WALL - 0.6 * R
                    || p[1] > WALL + 4.2 * R
                {
                    continue;
                }
                for i in 0..256 {
                    let dx = LEFT + i as f64 * DOOR / 256. - p[0];
                    if self.strain[body]==0. {
                        if dx.abs()<=R {y[i]=y[i].min(p[1]-(R*R-dx*dx).max(0.).sqrt());}
                    }else{
                        let a=R*(1.-self.strain[body]);let b=R*(1.-0.35*self.strain[body]);let(c,s)=(self.contact_angle[body].cos(),self.contact_angle[body].sin());
                        let xx=c*c/(a*a)+s*s/(b*b);let yy=s*s/(a*a)+c*c/(b*b);let xy=c*s*(1./(a*a)-1./(b*b));
                        let discriminant=yy+(xy*xy-xx*yy)*dx*dx;
                        if discriminant>=0. {y[i]=y[i].min(p[1]+(-xy*dx-discriminant.sqrt())/yy);}
                    }
                }
            }
        }
        let mut mean = 0.;
        for i in 0..256 {
            self.mask[i] = y[i].is_finite();
            self.trace[i] = if self.mask[i] { y[i] } else { WALL };
            self.wave[i] = (WALL - self.trace[i]) / (2.35 * R);
            mean += self.wave[i] / 256.;
        }
        let mut peak = 0.46f64;
        for v in &mut self.wave {
            *v -= mean;
            peak = peak.max(v.abs());
        }
        for v in &mut self.wave {
            *v /= peak;
        }
    }
}
pub struct Egress {
    sr: f64,
    pub crowd: Crowd,
    clock: f64,
    phase: f64,
    table: [f64; 256],
    hz: Option<f64>,
    gain: f64,
    block: [[f64; 2]; 768],
    pos: f64,
    converter: RateConverter,
}
impl Egress {
    pub fn new(sr: f64) -> Self {
        Self {
            sr,
            crowd: Crowd::new(),
            clock: 0.,
            phase: 0.,
            table: [0.; 256],
            hz: None,
            gain: 0.,
            block: [[0.; 2]; 768],
            pos: 768.,
            converter: RateConverter::new(48000., sr),
        }
    }
    pub fn action(&mut self, a: Action) {
        if matches!(a, Action::Reset) {
            *self = Self::new(self.sr);
        }
    }
    pub fn render_block(&mut self, p: Patch) {
        self.clock += 768. / 48000.;
        while self.clock >= 1. / 30. {
            self.clock -= 1. / 30.;
            self.crowd.step(1. / 60., p);
            self.crowd.step(1. / 60., p);
            self.crowd.measure(p.values[0]);
        }
        let hz = 440. * 2f64.powf((p.values[4].round() - 69.) / 12.);
        let previous = self.hz.unwrap_or(hz);
        let gain = 10f64.powf(p.values[5].round() / 20.);
        let sp = dft(&self.crowd.wave, 128);
        let mut target = [0.; 256];
        for k in 1..=128 {
            let harmonic = k as f64 * hz.max(previous);
            let weight = ((0.48 * 48000. - harmonic) / (0.10 * 48000.)).clamp(0., 1.);
            let weight = 0.5 - 0.5 * (PI * weight).cos();
            let f = if k == 128 { 1. } else { 2. };
            for i in 0..256 {
                let t = TAU * k as f64 * i as f64 / 256.;
                target[i] += f * weight * (sp[k][0] * t.cos() + sp[k][1] * t.sin()) / 256.;
            }
        }
        for i in 0..768 {
            let blend = (i + 1) as f64 / 768.;
            let freq = previous + (hz - previous) * blend;
            let phase = self.phase;
            self.phase = (self.phase + freq * 256. / 48000.) % 256.;
            let ix = phase.floor() as usize;
            let frac = phase.fract();
            let a = ix % 256;
            let b = (ix + 1) % 256;
            let old = self.table[a] + frac * (self.table[b] - self.table[a]);
            let new = target[a] + frac * (target[b] - target[a]);
            let x = ((old + blend * (new - old)) * (self.gain + blend * (gain - self.gain)))
                .clamp(-1., 1.) as f32 as f64;
            self.block[i] = [x, x];
        }
        self.table = target;
        self.hz = Some(hz);
        self.gain = gain;
    }
    fn native_sample(&mut self, p: Patch) -> [f64; 2] {
        if self.pos >= 768. {
            self.pos -= 768.;
            self.render_block(p);
        }
        let x = self.block[(self.pos as usize).min(767)];
        self.pos += 1.;
        x
    }
    pub fn sample(&mut self, p: Patch) -> [f64; 2] {
        if self.sr == 48000. {
            return self.native_sample(p);
        }
        while self.converter.needs() {
            let x = self.native_sample(p);
            self.converter.push(x);
        }
        self.converter.output()
    }
    pub fn view(&self) -> View {
        View {
            a: self.crowd.wave.to_vec(),
            lines: self
                .crowd
                .p
                .iter()
                .enumerate().map(|(i,p)| [p[0] / W, p[1] / H, self.crowd.strain[i], self.crowd.contact_angle[i]])
                .collect(),
            info: format!(
                "{} · {} exits",
                if self.crowd.path.is_empty() {
                    "Fragments"
                } else {
                    "Arch locked"
                },
                self.crowd.total
            ),
            ..View::default()
        }
    }
}

#[cfg(test)]
mod tests {
 use super::*;
 fn pair()->Crowd{let mut c=Crowd::new();c.pin.clear();for i in 0..N{c.p[i]=[20.+(i%20) as f64*11.,60.+(i/20) as f64*18.];}c.p[0]=[124.,110.];c.p[1]=[132.,110.];c}
 #[test] fn force_creates_opposing_collision_velocity(){
  let mut a=pair();let mut b=pair();let mut p=Patch::new(super::super::Engine::Egress);p.values[1]=0.;let mut strong=p;strong.values[6]=100.;
  a.step(1./60.,p);b.step(1./60.,strong);
  assert!(b.v[1][0]-b.v[0][0]>a.v[1][0]-a.v[0][0]);assert!(b.p[1][0]-b.p[0][0]>a.p[1][0]-a.p[0][0]);
 }
 #[test] fn soft_contacts_deform_recover_and_change_the_measured_contour(){
  let mut c=pair();let mut p=Patch::new(super::super::Engine::Egress);p.values[1]=0.;p.values[7]=1.;
  for _ in 0..8 {c.p[0]=[124.,110.];c.p[1]=[130.,110.];c.step(1./60.,p);}
  assert!(c.strain[0]>0.005);let strain=c.strain[0];
  c.p[0]=[130.,WALL+R];for i in 1..N{c.p[i]=[20.,100.];}c.pin.clear();c.cooldown=10.;c.measure(1.);let soft=c.wave;
  let saved=c.strain[0];c.strain[0]=0.;c.measure(1.);assert_ne!(soft,c.wave);c.strain[0]=saved;
  for _ in 0..300 {for i in 0..N {c.p[i]=[20.+(i%20) as f64*11.,60.+(i/20) as f64*18.];}c.step(1./60.,p);}
  assert!(c.strain[0].abs()<strain*0.01,"strain {} did not recover from {}",c.strain[0],strain);
 }
 #[test] fn crowd_force_and_softness_reach_the_rendered_sound(){
  let mut a=Egress::new(48000.);let mut b=Egress::new(48000.);let p=Patch::new(super::super::Engine::Egress);let mut pushed=p;pushed.values[0]=10.;pushed.values[6]=100.;pushed.values[7]=1.;
  let mut difference=0.;for _ in 0..100 {a.render_block(p);b.render_block(pushed);for (x,y) in a.block.iter().zip(b.block.iter()){assert!(y.iter().all(|v|v.is_finite()&&v.abs()<=1.));difference+=(x[0]-y[0]).abs();}}
  assert!(difference>0.1);assert_ne!(a.crowd.p,b.crowd.p);assert_eq!(a.hz,b.hz,"Crowd motion must not transpose the oscillator");
 }
 #[test] fn stronger_drive_compresses_soft_bodies_more_and_jambs_accept_the_smaller_body(){
  let mut low=pair();let mut high=pair();let mut p=Patch::new(super::super::Engine::Egress);p.values[1]=0.;p.values[7]=1.;let mut strong=p;strong.values[6]=100.;
  for _ in 0..6 {for c in [&mut low,&mut high]{c.p[0]=[124.,110.];c.p[1]=[130.,110.];}low.step(1./60.,p);high.step(1./60.,strong);}
  assert!(high.strain[0]>low.strain[0]);assert!(high.radius(0,1.,0.)<low.radius(0,1.,0.));
  let clearance=(high.radius(0,1.,0.)+low.radius(0,1.,0.))*0.5;
  let x=LEFT+clearance;let y=WALL-2.;high.p[0]=[x,y];high.walls(strong);
  assert!((high.p[0][0]-x).abs()<1e-8,"compressed body was still blocked by rigid radius");
  low.p[0]=[x,y];low.walls(p);assert!(low.p[0][0]>x+1e-5);
 }
 #[test] fn maximum_speed_force_and_softbody_remain_finite_and_bounded(){
  let mut c=Crowd::new();let mut p=Patch::new(super::super::Engine::Egress);p.values[0]=10.;p.values[6]=100.;p.values[7]=1.;
  for frame in 0..900 {c.step(1./60.,p);if frame%2==0{c.measure(p.values[0]);}assert!(c.p.iter().flatten().chain(c.v.iter().flatten()).chain(c.wave.iter()).all(|x|x.is_finite()));assert!(c.strain.iter().all(|x|(-0.12..=0.65).contains(x)));assert!(c.p.iter().all(|p|p[0]>0.&&p[0]<W&&p[1]<=H+R*1.2));}
  assert!(c.total>0);
 }
}
