//! Rust port of Cardinal 128 UIColor.frag.wgsl's studio-light response.
//! Used by the offline baker only. UI interaction samples persistent artwork.
use crate::faceplate_layout as layout;
use std::io::Write;
pub const WIDTH: usize = layout::WIDTH as usize;
type V = [f64; 3];
fn add(a:V,b:V)->V { std::array::from_fn(|i|a[i]+b[i]) }
fn sub(a:V,b:V)->V { std::array::from_fn(|i|a[i]-b[i]) }
fn mul(a:V,b:f64)->V { a.map(|x|x*b) }
fn dot(a:V,b:V)->f64 { a.into_iter().zip(b).map(|(a,b)|a*b).sum() }
fn unit(a:V)->V { mul(a,1./dot(a,a).sqrt().max(1e-12)) }
fn cross(a:V,b:V)->V { [a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]] }
fn smooth(a:f64,b:f64,x:f64)->f64 { let t=((x-a)/(b-a)).clamp(0.,1.);t*t*(3.-2.*t) }
pub fn shade(x:f64,y:f64,base:f64,face:u8,spec:f64,gloss:f64,height:usize)->[u8;3] {
    if spec<=0.0001 { return [(base.clamp(0.,1.)*255.).round() as u8;3]; }
    let position=[x/WIDTH as f64*2.-1.,1.-y/height as f64*2.,0.];
    let normal=match face {1=>unit([0.,1.,0.72]),2=>unit([if position[0]>=0. {1.} else {-1.},0.,0.72]),_=>[0.,0.,1.]};
    // Authored Cardinal lightbox position, unchanged radius and orbit convention.
    let az=272.68804931640625_f64.to_radians();let el=41.88401794433594_f64.to_radians();
    let light=[az.cos()*el.cos()*2.4,az.sin()*el.cos()*2.4,el.sin()*2.4];
    let direction=unit(mul(light,-1.));let to_light=sub(light,position);let distance=dot(to_light,to_light).max(0.0001);let ld=unit(to_light);
    let up=if direction[2].abs()>0.94 {[0.,1.,0.]} else {[0.,0.,1.]};
    let right=unit(cross(direction,up));let fixture_up=unit(cross(right,direction));let ray=mul(ld,-1.);let forward=dot(ray,direction);
    let ax=dot(ray,right).abs()/forward.max(0.0001);let ay=dot(ray,fixture_up).abs()/forward.max(0.0001);
    let barn=if forward>0. {(1.-smooth(0.4245,0.7002,ax))*(1.-smooth(0.3057,0.5095,ay))} else {0.};
    let view=unit(sub([0.,0.,3.2],position));let half=unit(add(ld,view));let ndoth=dot(normal,half).max(0.);
    let attenuation=1./(1.+distance*0.16);let highlight=ndoth.powf(18.+78.*spec);
    let wash=barn*attenuation*spec*(0.10+dot(normal,ld).max(0.)*0.24+(1.-dot(normal,ld).abs())*0.10);
    let reflection=highlight*barn*attenuation*spec*0.92;
    let clearcoat=(ndoth.powf(72.+348.*gloss)*3.25+ndoth.powf(22.+50.*gloss)*0.34)*barn*attenuation*spec*gloss*(0.82+(1.-dot(normal,view).max(0.)).powi(5)*1.65);
    let value=(base+wash*(1.-gloss*0.72)+reflection*(1.-gloss*0.42)+clearcoat).clamp(0.,1.);
    [(value*255.).round() as u8;3]
}
pub struct Canvas { pub pixels:Vec<u8>, height:usize }
impl Canvas {
 pub fn new(height:usize)->Self { Self { pixels: vec![5;WIDTH*height*3],height } }
 fn polygon(&mut self,points:&[[f64;2]],base:f64,face:u8,spec:f64) {
  let xmin=points.iter().map(|p|p[0]).fold(f64::INFINITY,f64::min).max(0.) as usize;let xmax=points.iter().map(|p|p[0]).fold(0.,f64::max).ceil().min(WIDTH as f64) as usize;
  let ymin=points.iter().map(|p|p[1]).fold(f64::INFINITY,f64::min).max(0.) as usize;let ymax=points.iter().map(|p|p[1]).fold(0.,f64::max).ceil().min(self.height as f64) as usize;
  for y in ymin..ymax {for x in xmin..xmax {let p=[x as f64+0.5,y as f64+0.5];let mut inside=false;let mut j=points.len()-1;
   for i in 0..points.len(){let a=points[i];let b=points[j];if (a[1]>p[1])!=(b[1]>p[1]) && p[0]<(b[0]-a[0])*(p[1]-a[1])/(b[1]-a[1])+a[0]{inside=!inside;}j=i;}
   if inside {let color=shade(p[0],p[1],base,face,spec,0.,self.height);let at=(y*WIDTH+x)*3;self.pixels[at..at+3].copy_from_slice(&color);}
  }}
 }
 pub fn rect(&mut self,x:f64,y:f64,w:f64,h:f64,base:f64,spec:f64){self.polygon(&[[x,y],[x+w,y],[x+w,y+h],[x,y+h]],base,0,spec);}
 pub fn raised(&mut self,x:f64,y:f64,w:f64,h:f64,depth:f64,base:f64,spec:f64){
  // Cardinal's front/top/left geometry and +0.10 / -0.03 face colours.
  self.polygon(&[[x-depth,y-depth],[x+w-depth,y-depth],[x+w,y],[x,y]],base+0.10,1,spec);
  self.polygon(&[[x-depth,y-depth],[x,y],[x,y+h],[x-depth,y+h-depth]],(base-0.03).max(0.),2,spec);
  self.rect(x,y,w,h,base,spec);
 }
 pub fn recessed(&mut self,x:f64,y:f64,w:f64,h:f64,d:f64){
  self.rect(x,y,w,h,0.,0.2);
  self.polygon(&[[x,y],[x+w,y],[x+w-d,y+d],[x+d,y+d]],0.005,1,0.3);
  self.polygon(&[[x,y],[x+d,y+d],[x+d,y+h-d],[x,y+h]],0.0,2,0.3);
  self.polygon(&[[x,y+h],[x+w,y+h],[x+w-d,y+h-d],[x+d,y+h-d]],0.075,1,0.7);
  self.polygon(&[[x+w,y],[x+w,y+h],[x+w-d,y+h-d],[x+w-d,y+d]],0.04,2,0.5);
  self.rect(x+d,y+d,w-2.*d,h-2.*d,0.,0.68);
 }
 pub fn write(&self,path:&str){let mut f=std::fs::File::create(path).unwrap();write!(f,"P6\n{} {}\n255\n",WIDTH,self.height).unwrap();f.write_all(&self.pixels).unwrap();}
}
pub fn bake(path: &str) {
    let height = f64::from(layout::BAKED_LOADED_HEIGHT);
    let margin = f64::from(layout::FRAME_MARGIN);
    let frame_top = 5.;
    let frame_bevel = 3.;
    let frame_right = WIDTH as f64 - margin;
    let frame_bottom = height - margin;
    let frame_width = frame_right - margin;
    let frame_height = frame_bottom - frame_top;
    let well_y = f64::from(layout::WELL_Y);
    let well_bevel = f64::from(layout::WELL_BEVEL);
    // Keep the bottom bevel inside the footer slice rather than stretching it with the well.
    let well_bottom = height - f64::from(layout::FOOTER_HEIGHT) + well_bevel + 2.;
    let mut c = Canvas::new(height as usize);
    c.rect(
        margin + 1.,
        frame_top + 1.,
        frame_width + 3.,
        frame_height + 4.,
        0.,
        0.,
    );
    c.raised(margin, frame_top, frame_width, frame_height, frame_bevel, 0., 1.);
    c.rect(frame_right - 1., frame_top, 2., frame_height, 0.022, 0.4);
    c.rect(margin, frame_bottom - 1., frame_width, 2., 0.040, 0.6);
    c.recessed(
        f64::from(layout::WELL_X),
        well_y,
        f64::from(layout::WELL_WIDTH),
        well_bottom - well_y,
        well_bevel,
    );
    c.write(path);
}
