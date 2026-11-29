#include "dsp/QEngine.h"
#include "dsp/CEngine.h"
#include "dsp/TEngine.h"
#include <fstream>
#include <iostream>
using namespace starried;
int main(int argc,char**argv){std::ofstream o(argv[1],std::ios::binary);for(double sr:{8000.,44100.,96000.}){QEngine q;CEngine c;TEngine t;q.prepare(sr);c.prepare(sr);t.prepare(sr);QParams qp;CParams cp;TParams tp;uint32_t noise=42;
for(uint32_t i=0;i<24000;i++){
if(i==0){qp.wet=.82;cp.wet=.9;tp.wet=.91;tp.heat=.8;q.setParams(qp);c.setParams(cp);t.setParams(tp);}
if(i==6000){qp.space=1.6;qp.decay=9.;qp.flux=.83;qp.damping=14000.;cp.size=1.8;cp.cnot=false;cp.drive=.9;cp.motion=8.;cp.character=.87;tp.size=.9;tp.mode=2;tp.motion=.91;tp.predelay=90.;tp.speed=.92;tp.output=-3.;q.setParams(qp);c.setParams(cp);t.setParams(tp);}
if(i==9000){q.clear();c.clear();t.clear();t.dumpHeat();}
if(i==12000){q.newPattern();t.newPattern();tp.mode=3;tp.freeze=true;t.setParams(tp);}
if(i==15000){q.hardReset();c.hardReset();t.hardReset();}
if(i==18000){qp.space=.65;qp.wet=1;qp.flux=1;cp.cnot=true;cp.size=.35;cp.damping=800;tp.mode=1;tp.freeze=false;tp.size=.05;tp.heat=1;tp.cooling=.15;q.setParams(qp);c.setParams(cp);t.setParams(tp);}
noise^=noise<<13;noise^=noise>>17;noise^=noise<<5;double n=noise/2147483648.-1.;double l=.18*sin(i*.047)+.06*n;double r=-.13*sin(i*.029)+.04*n;if(i==50)l=3.;if(i>21000){l=0;r=0;}
for(auto x:{q.tick(l,r),c.tick(l,r),t.tick(l,r)}){if(i%17==0){o.write((char*)&x.l,8);o.write((char*)&x.r,8);}}
}
} }
