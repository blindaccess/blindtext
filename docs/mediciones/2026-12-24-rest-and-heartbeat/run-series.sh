# beat.sh NAME REST BEAT REPS: rest series with an optional heartbeat, with begin and end times for the energy log
cd ~/voz-media; export ORT_DISABLE_TELEMETRY=1; H=hp/es_AR-daniela-high
date +%s.%N > series/$1.begin
./piper_beat $PWD/hp/libonnxruntime.so.1.31.1 $H.onnx.json $H.encoder.onnx $H.decoder.onnx $4 --perfil 2,2,64,128,16 --reposo-segundos $2 ${3:+--latido-segundos $3} > series/$1.csv 2> series/$1.log
echo "exit $? $(wc -l < series/$1.csv)"; date +%s.%N > series/$1.end
