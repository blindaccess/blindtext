/* Float throughput of the graphics card with a GL compute shader, and of the processor with SSE. */
#define GL_GLEXT_PROTOTYPES
#include <EGL/egl.h>
#include <EGL/eglext.h>
#include <GL/gl.h>
#include <GL/glext.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <xmmintrin.h>
static double now(void){struct timespec t;clock_gettime(CLOCK_MONOTONIC,&t);return t.tv_sec+t.tv_nsec*1e-9;}
static GLuint build(const char*src){GLuint s=glCreateShader(GL_COMPUTE_SHADER);glShaderSource(s,1,&src,0);glCompileShader(s);
 GLint ok;char log[2000];glGetShaderiv(s,GL_COMPILE_STATUS,&ok);if(!ok){glGetShaderInfoLog(s,2000,0,log);printf("shader: %s\n",log);exit(1);}
 GLuint p=glCreateProgram();glAttachShader(p,s);glLinkProgram(p);glGetProgramiv(p,GL_LINK_STATUS,&ok);if(!ok){glGetProgramInfoLog(p,2000,0,log);printf("link: %s\n",log);exit(1);}return p;}
/* pure multiply-add: 65536 items x 256 steps x vec4 */
static const char*MAD="#version 430\nlayout(local_size_x=64) in;layout(std430,binding=0) buffer B{vec4 b[];};\n"
"void main(){vec4 x=b[gl_GlobalInvocationID.x],y=x*.5+.1;for(int i=0;i<64;i++){x=x*y+y;y=y*x+x;x=x*.5+y*.1;y=y*.5+x*.1;}b[gl_GlobalInvocationID.x]=x+y;}";
/* the work of a voice: 256x256 dense product per frame, like a convolution of the decoder (N channels, 1x3 kernel, 512 frames) */
static const char*CONV="#version 430\nlayout(local_size_x=64) in;layout(std430,binding=0) readonly buffer A{vec4 a[];};layout(std430,binding=1) readonly buffer W{vec4 w[];};layout(std430,binding=2) writeonly buffer O{float o[];};\n"
"void main(){uint c=gl_GlobalInvocationID.x,f=gl_GlobalInvocationID.y;float s=0.;for(uint k=0u;k<3u;k++)for(uint i=0u;i<64u;i++)s+=dot(a[(f+k)*64u+i],w[(c*3u+k)*64u+i]);o[f*256u+c]=s;}";
int main(void){
 EGLDisplay d=eglGetPlatformDisplay(EGL_PLATFORM_SURFACELESS_MESA,0,0);eglInitialize(d,0,0);eglBindAPI(EGL_OPENGL_API);
 EGLint at[]={EGL_CONTEXT_MAJOR_VERSION,4,EGL_CONTEXT_MINOR_VERSION,3,EGL_NONE};EGLContext c=eglCreateContext(d,EGL_NO_CONFIG_KHR,0,at);
 if(!eglMakeCurrent(d,0,0,c)){puts("no context");return 1;}printf("renderer: %s\n",glGetString(GL_RENDERER));
 GLuint b[3];glGenBuffers(3,b);enum{N=65536,CH=256,F=512};float*z=malloc(sizeof(float)*4*N*4);for(int i=0;i<4*N*4;i++)z[i]=.01f*(i%7);
 glBindBufferBase(GL_SHADER_STORAGE_BUFFER,0,b[0]);glBufferData(GL_SHADER_STORAGE_BUFFER,16*N,z,GL_DYNAMIC_COPY);
 GLuint p=build(MAD);float out[4];glUseProgram(p);
 for(int r=0;r<4;r++){double t=now();for(int k=0;k<4;k++){glDispatchCompute(N/64,1,1);glMemoryBarrier(GL_ALL_BARRIER_BITS);}glGetBufferSubData(GL_SHADER_STORAGE_BUFFER,0,16,out);t=now()-t;
  printf("gpu mad: %.1f GFLOPS\n",4.*N*64*4*(2+2+3+3)/t/1e9);}
 glDispatchCompute(1,1,1);glMemoryBarrier(GL_ALL_BARRIER_BITS);glGetBufferSubData(GL_SHADER_STORAGE_BUFFER,0,16,out);
 double best=1,sum=0;for(int r=0;r<200;r++){double t=now();glDispatchCompute(1,1,1);glMemoryBarrier(GL_ALL_BARRIER_BITS);glGetBufferSubData(GL_SHADER_STORAGE_BUFFER,0,16,out);t=now()-t;sum+=t;if(t<best)best=t;}
 printf("gpu round trip: best %.3f ms mean %.3f ms\n",best*1e3,sum/200*1e3);
 size_t na=(F+3)*CH,nw=(size_t)CH*3*CH,no=F*CH;float*A=aligned_alloc(16,na*4+16-(na*4)%16),*W=aligned_alloc(16,nw*4),*O=malloc(no*4),*G=malloc(no*4);
 for(size_t i=0;i<na;i++)A[i]=.001f*(i%113);for(size_t i=0;i<nw;i++)W[i]=.001f*(i%97);
 glBindBufferBase(GL_SHADER_STORAGE_BUFFER,0,b[0]);glBufferData(GL_SHADER_STORAGE_BUFFER,na*4,A,GL_DYNAMIC_DRAW);
 glBindBufferBase(GL_SHADER_STORAGE_BUFFER,1,b[1]);glBufferData(GL_SHADER_STORAGE_BUFFER,nw*4,W,GL_STATIC_DRAW);
 glBindBufferBase(GL_SHADER_STORAGE_BUFFER,2,b[2]);glBufferData(GL_SHADER_STORAGE_BUFFER,no*4,0,GL_DYNAMIC_READ);
 p=build(CONV);glUseProgram(p);double fl=2.*F*CH*3*CH;
 for(int r=0;r<4;r++){double t=now();glBindBuffer(GL_SHADER_STORAGE_BUFFER,b[0]);glBufferSubData(GL_SHADER_STORAGE_BUFFER,0,na*4,A);glDispatchCompute(CH/64,F,1);glMemoryBarrier(GL_ALL_BARRIER_BITS);glBindBuffer(GL_SHADER_STORAGE_BUFFER,b[2]);glGetBufferSubData(GL_SHADER_STORAGE_BUFFER,0,no*4,G);t=now()-t;
  printf("gpu conv: %.1f ms %.2f GFLOPS\n",t*1e3,fl/t/1e9);}
 for(int r=0;r<3;r++){double t=now();for(int f=0;f<F;f++)for(int c2=0;c2<CH;c2++){__m128 s0=_mm_setzero_ps(),s1=s0;for(int k=0;k<3;k++){float*x=A+(f+k)*CH,*w=W+((size_t)c2*3+k)*CH;for(int i=0;i<CH;i+=8){s0=_mm_add_ps(s0,_mm_mul_ps(_mm_load_ps(x+i),_mm_load_ps(w+i)));s1=_mm_add_ps(s1,_mm_mul_ps(_mm_load_ps(x+i+4),_mm_load_ps(w+i+4)));}}float v[4];_mm_storeu_ps(v,_mm_add_ps(s0,s1));O[f*CH+c2]=v[0]+v[1]+v[2]+v[3];}
  t=now()-t;printf("cpu conv, one core: %.1f ms %.2f GFLOPS\n",t*1e3,fl/t/1e9);}
 double e=0;for(size_t i=0;i<no;i++){double q=O[i]-G[i];q=q<0?-q:q;if(q>e)e=q;}printf("largest difference %.2e of %.2f, gl error %d\n",e,O[no-1],glGetError());return 0;}
