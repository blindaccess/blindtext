export XDG_RUNTIME_DIR=/run/user/1000
for i in $(seq 1 ${1:-10}); do
  pid=$(systemctl --user show -p MainPID --value blindtext)
  if [ "$pid" != 0 ] && [ -r /proc/$pid/smaps_rollup ]; then
    voz=eSpeak; grep -q RHVoice_core /proc/$pid/maps && voz=Mateo
    echo "$(date +%T) $voz $(awk '/^Rss|^Pss:|^Private_(Clean|Dirty)|^Swap:/{v[$1]+=$2} END{printf "rss %.1f pss %.1f propia %.1f swap %.1f MB", v["Rss:"]/1024, v["Pss:"]/1024, (v["Private_Clean:"]+v["Private_Dirty:"])/1024, v["Swap:"]/1024}' /proc/$pid/smaps_rollup) $(awk '/VmHWM/{printf "pico %.1f MB", $2/1024}' /proc/$pid/status) cpu_s $(awk '{print ($14+$15)/100}' /proc/$pid/stat) edad_s $(ps -o etimes= -p $pid | tr -d ' ')"
  fi
  sleep ${2:-10}
done
