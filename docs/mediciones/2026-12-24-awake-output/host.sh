#!/bin/bash
# Sample the energy counters of the processor on the host: host.sh SECONDS
end=$(($(date +%s) + $1)); z=/sys/class/powercap
while [ "$(date +%s)" -lt $end ]; do
  echo "$(date +%s.%N) $(cat $z/intel-rapl:0/energy_uj) $(cat $z/intel-rapl:0:0/energy_uj) $(cat $z/intel-rapl:1/energy_uj)"
  sleep 0.5
done
