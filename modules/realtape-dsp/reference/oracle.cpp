#include "tapephysics.h"
#include <fstream>
#include <iomanip>
#include <iostream>
#include <cmath>
int main(int argc,char**argv){std::ofstream out(argv[1],std::ios::binary);const double rates[]={32000,44100,48000,88200,96000,176400,192000};for(double fs:rates){reelisticpro::Tape t;t.prepare(fs);t.setSeed(0x123456789ULL);t.configure(3);t.setColor(.35);t.reset(.47,1,293.15,1,true);std::cout<<fs<<" "<<t.latency()<<"\n";for(int n=0;n<4096;++n){if(n==1024){t.configure(0);t.setColor(.91);}if(n==2048)t.setQuality(true);if(n==3072)t.configure(4);double x=.17*std::sin(2*3.14159265358979323846*997*n/fs)+.07*std::sin(2*3.14159265358979323846*7431*n/fs);if(n%713==0)x+=.6;double drive=n<2048?.47:1.11;double bias=n<2048?1.:.56;double temp=n<2048?293.15:375;double mix=n<3072?1.:.37;double y=t.process(x,drive,bias,temp,mix,n<3072,std::abs(x));out.write(reinterpret_cast<char*>(&y),8);}}}
