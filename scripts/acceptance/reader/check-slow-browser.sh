#!/bin/bash
# Type in the address bar of a browser that has little processor, and print what the reader says.
# Usage, in the VM: check-slow-browser.sh NEW_FOLDER READER_BINARY QUOTA_US chromium|firefox KEY...
# QUOTA_US is the processor of the browser in each 100000 us. The result goes to the new folder, and the
# keys are the ones of check-address-bar.sh. It needs sudo without a password.
set -u
[ "$#" -ge 4 ] || { sed -n '2,7p' "$0"; exit 2; }
repository=$(cd "$(dirname -- "$0")/../../.." && pwd) || exit 1
# The result needs a folder of its own, which is never an old one.
case $1 in *$'\n'*) echo "The folder has a newline in its name."; exit 2 ;; esac
mkdir -- "$1" && output=$(cd -- "$1" && pwd) || exit 1
reader=$2; quota=$3; browser=$4; shift 4
program=chromium; [ "$browser" != firefox ] || program=firefox-esr
group=/sys/fs/cgroup/blindtext-slow-$$
sudo -n mkdir "$group" && trap 'sudo -n rmdir "$group" 2>/dev/null' EXIT || exit 1
echo "$quota 100000" | sudo -n tee "$group/cpu.max" >/dev/null || exit 1

# The browser goes to the slow group before it starts.
mkdir "$output/bin" || exit 1
cat >"$output/bin/$program" <<SH || exit 1
#!/bin/bash
echo \$\$ | sudo -n tee $group/cgroup.procs >/dev/null || exit 1
exec /usr/bin/$program "\$@"
SH
chmod +x "$output/bin/$program" || exit 1
PATH=$output/bin:$PATH READER=$reader bash "$repository/scripts/acceptance/reader/check-address-bar.sh" \
    "$repository" "$output/bar" "$browser" insert "" "$@" >"$output/bar.log" 2>&1
status=$?
cut -c1-200 "$output/bar/$browser.speech" || exit 1
exit "$status"
