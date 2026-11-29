#include "tapephysics.h"
#include <chrono>
#include <cmath>
#include <iostream>
int main(){for(double fs:{48000.,96000.,192000.}){reelisticpro::Tape t;t.prepare(fs);t.setSeed(0x123456789ULL);t.configure(3);t.setColor(.35);t.reset(.47,1,293.15,1,true);double signal[4096];for(int i=0;i<4096;++i)signal[i]=.17*std::sin(2*3.14159265358979323846*997*i/fs)+.07*std::sin(2*3.14159265358979323846*7431*i/fs);double sum=0;auto before=std::chrono::steady_clock::now();for(int i=0;i<1048576;++i)sum+=t.process(signal[i&4095],.47,1,293.15,1,true,std::abs(signal[i&4095]));double sec=std::chrono::duration<double>(std::chrono::steady_clock::now()-before).count();std::cout<<fs<<" "<<sec<<" "<<sum<<"\n";}}
