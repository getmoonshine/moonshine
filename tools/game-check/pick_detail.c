#define _GNU_SOURCE
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdint.h>
#include <sys/mman.h>
#include <sys/syscall.h>
#include <unistd.h>
#include <asm/prctl.h>
#define B 0x140000000ull
typedef void (__attribute__((ms_abi)) *Pick)(uint32_t*,uint32_t*,const uint8_t*,uint32_t,uint8_t,uint32_t,float,uint32_t,uint8_t,float);
int main(){ FILE*f=fopen(getenv("GAME_EXE"),"rb"); fseek(f,0,2); long n=ftell(f); rewind(f); uint8_t*d=malloc(n); if(fread(d,1,n,f)!=n) return 1;
 uint32_t pe=*(uint32_t*)(d+0x3c); int c=*(uint16_t*)(d+pe+6),oh=*(uint16_t*)(d+pe+20);
 if(mmap((void*)B,0xb080000,7,MAP_PRIVATE|MAP_ANONYMOUS|MAP_FIXED,-1,0)==MAP_FAILED){perror("map");return 1;}
 for(int i=0;i<c;i++){uint8_t*s=d+pe+24+oh+40*i; uint32_t vs=*(uint32_t*)(s+8),va=*(uint32_t*)(s+12),rs=*(uint32_t*)(s+16),rp=*(uint32_t*)(s+20); memcpy((void*)(B+va),d+rp,rs<vs?rs:vs);}
 static uint8_t teb[4096],t0[8192]; static uint64_t tls[256]; for(int i=0;i<256;i++)tls[i]=(uint64_t)t0; *(uint64_t*)(teb+0x58)=(uint64_t)tls; t0[8]=1;
 syscall(SYS_arch_prctl,ARCH_SET_GS,teb);
 static uint8_t m[0x200]; for(int o=0x50;o<=0x68;o+=8)*(uint64_t*)(m+o)=1; float*D=(float*)(m+0x70); D[0]=10;D[1]=20;D[2]=40;D[3]=80; *(float*)(m+0x2c)=5;
 float*T=(float*)(B+0xa15e128); Pick p=(Pick)(B+0xb0760); int bad=0; float ds[]={5,9,9.9,12,15,19.5,25,35,39,50,79,90};
 for(int fl=0;fl<2;fl++) for(int i=0;i<12;i++){ uint32_t r[3][2]; for(int k=0;k<3;k++){ r[k][0]=77;r[k][1]=99; *T=k?0.5f:1.0f; p(&r[k][0],&r[k][1],m,fl?0x7ff8|3:0x7fff,0,4,ds[i],9,0,k==2?2.0f:1.0f);} 
  printf("%5.1f m: at 1: %u/%u   at 0.5: %u/%u   0.5 undone: %u/%u\n",ds[i],r[0][0],r[0][1],r[1][0],r[1][1],r[2][0],r[2][1]); bad+=memcmp(r[0],r[2],8)!=0;}
 printf("differences between 1 and undone: %d\n",bad); }
