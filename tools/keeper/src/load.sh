# What the worker's machine does over about a second, for the keeper's
# journal (src/worker.rs, `load_said`): four readings of the GPU's use,
# %, and memory, MiB; the container's CPU time at both ends, microseconds,
# with the clock's, ns; and the host's load average.
used() { if [ -r /sys/fs/cgroup/cpu.stat ]; then while read -r name value; do [ "$name" = usage_usec ] && echo "$value"; done < /sys/fs/cgroup/cpu.stat; elif [ -r /sys/fs/cgroup/cpuacct/cpuacct.usage ]; then echo $(( $(cat /sys/fs/cgroup/cpuacct/cpuacct.usage) / 1000 )); else echo 0; fi; }
a=$(used); t=$(date +%s%N)
for i in 1 2 3 4; do nvidia-smi --query-gpu=utilization.gpu,memory.used --format=csv,noheader,nounits | head -n 1; sleep 0.25; done
echo "cpu $a $(used) $t $(date +%s%N)"; cut -d' ' -f1 /proc/loadavg
