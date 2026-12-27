# ort.sh: build ONNX Runtime 1.31.1 with the XNNPACK provider
set -e
sudo apt-get install -y -q cmake ninja-build python3-venv patch curl >/dev/null 2>&1
rm -rf ~/bt/target/debug; mkdir -p ~/ortsrc; cd ~/ortsrc
[ -d onnxruntime-1.31.1 ] || { curl -sSL -o ../ort-src.tgz https://github.com/microsoft/onnxruntime/archive/refs/tags/v1.31.1.tar.gz; ls -l ../ort-src.tgz; sha256sum ../ort-src.tgz; tar xzf ../ort-src.tgz; }
df -h / | tail -1
cmake -S onnxruntime-1.31.1/cmake -B b -G Ninja -DCMAKE_BUILD_TYPE=Release -Donnxruntime_BUILD_SHARED_LIB=ON -Donnxruntime_BUILD_UNIT_TESTS=OFF -Donnxruntime_USE_XNNPACK=ON -DPython_EXECUTABLE=/usr/bin/python3 -DPYTHON_EXECUTABLE=/usr/bin/python3 -Donnxruntime_ENABLE_LTO=OFF -DCMAKE_COMPILE_WARNING_AS_ERROR=OFF
time cmake --build b -j 7
ls -l b/libonnxruntime.so*; df -h / | tail -1; echo END
