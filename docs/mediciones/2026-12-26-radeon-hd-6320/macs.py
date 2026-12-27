"""Multiply-adds of the decoder of a Piper voice for each second of audio, read from its weights."""
import sys, struct
def varint(b,i):
    r=s=0
    while True:
        c=b[i]; i+=1; r|=(c&127)<<s; s+=7
        if c<128: return r,i
def fields(b):
    i=0
    while i<len(b):
        k,i=varint(b,i); f,w=k>>3,k&7
        if w==0: v,i=varint(b,i)
        elif w==2: n,i=varint(b,i); v=b[i:i+n]; i+=n
        elif w==5: v=b[i:i+4]; i+=4
        else: v=b[i:i+8]; i+=8
        yield f,v
def ints(v): 
    if isinstance(v,int): return [v]
    o=[];i=0
    while i<len(v): x,i=varint(v,i); o.append(x)
    return o
g=next(v for f,v in fields(memoryview(open(sys.argv[1],'rb').read())) if f==7)
dims={}; nodes=[]
for f,v in fields(g):
    if f==5:
        d=[];name=''
        for a,x in fields(v):
            if a==1: d+=ints(x)
            if a==8: name=bytes(x).decode()
        dims[name]=d
    if f==1:
        n={'i':[],'o':[],'a':{}}
        for a,x in fields(v):
            if a==1: n['i'].append(bytes(x).decode())
            if a==2: n['o'].append(bytes(x).decode())
            if a==4: n['op']=bytes(x).decode()
            if a==5:
                an='';iv=[]
                for q,y in fields(x):
                    if q==1: an=bytes(y).decode()
                    if q in(3,8): iv+=ints(y)
                n['a'][an]=iv
        nodes.append(n)
rate={}; total=0; convs=0
from math import prod
for n in nodes:
    r=max([rate.get(x,0) for x in n['i']]+[0])
    if n['op'] in('Conv','ConvTranspose') and n['i'][1] in dims:
        r=r or 1; d=dims[n['i'][1]]; s=prod(n['a'].get('strides',[1]))
        m=prod(d); 
        if n['op']=='Conv': out=r/s; total+=m*out
        else: out=r*s; total+=m*r
        convs+=1; r=out
    for o in n['o']: rate[o]=r
print('convolutions',convs,'samples per frame',max(rate.values()),'GMAC per second of audio %.1f'%(total*22050/256/1e9))
