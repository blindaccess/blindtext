cd ~; O=$(mktemp -d ~/xnnpack-XXXX); P=bt/target/release/examples/piper_benchmark; V=voice/es_AR-daniela-high; export ORT_DISABLE_TELEMETRY=1
b(){ $P $PWD/$L $V.onnx.json $V.encoder.onnx $V.decoder.onnx 4 --perfil $2,2,64,128,16 >> $O/$1.csv 2>> $O/log; }
L=$(ls ortsrc/b/libonnxruntime.so.1.* | head -1)
for r in 1 2 3 4 5; do b cpu 4; CHECK_XNNPACK=1 b both 4; CHECK_XNNPACK=4 b xnn 1; done
echo $O; python3 - $O <<'P'
import sys,statistics as s
for n in('cpu','both','xnn'):
    r=[l.strip().split(',') for l in open(f'{sys.argv[1]}/{n}.csv')]
    for p in('corto','medio','largo'):
        v=[int(q[5])/1e6 for q in r if q[0]==p]; x=sorted(v); t=[int(q[6])/1e6 for q in r if q[0]==p]
        print(n,p,len(x),'p50',round(s.median(x),1),'max',round(x[-1],1),'total',round(s.median(t)),'rounds',[round(s.median(v[i:i+4])) for i in range(0,len(v),4)])
P
