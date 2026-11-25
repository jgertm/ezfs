#!/bin/bash
# Runs as root when the rented container starts (vast.ai's "on-start
# script"), from the keeper's src/onstart.sh. It readies the GPU worker
# and arms its dead man's switch; the keeper then starts NativeLink over
# SSH (src/setup.sh). Placeholders in @...@ are filled in by the keeper.
mkdir -p /run/flightsim
exec >>/var/log/flightsim-onstart.log 2>&1
set -u
fail() { echo "$*" >/run/flightsim/failed; echo "$*"; exit 1; }

# The dead man's switch. The keeper's SSH session touches the heartbeat
# every 30 s. If nothing has for @DEADMAN@ s, because the keeper or its
# machine died, the instance destroys itself with the key vast.ai gives
# every container for that, so that it cannot bill on with nobody to use
# it. It runs from the start: an instance the keeper never reaches goes
# the same way.
touch /run/flightsim/heartbeat
key=${CONTAINER_API_KEY:-$(tr '\0' '\n' </proc/1/environ | sed -n 's/^CONTAINER_API_KEY=//p')}
id=${CONTAINER_ID:-$(tr '\0' '\n' </proc/1/environ | sed -n 's/^CONTAINER_ID=//p')}
cat >/run/flightsim/deadman <<DEADMAN
#!/bin/bash
while sleep 60; do
  age=\$(( \$(date +%s) - \$(stat -c %Y /run/flightsim/heartbeat) ))
  if [ "\$age" -gt @DEADMAN@ ]; then
    echo "\$(date) no heartbeat for \$age s: destroying instance $id"
    curl -sS -X DELETE -H "Authorization: Bearer $key" "https://console.vast.ai/api/v0/instances/$id/"
    # Should that fail, the keeper's next start destroys it.
  fi
done
DEADMAN
chmod 700 /run/flightsim/deadman

export DEBIAN_FRONTEND=noninteractive
# libegl1: without it the NVIDIA Vulkan driver does not load and Chrome
# quietly draws on a software Vulkan. curl: the switch and NativeLink.
# file: Bazel's test wrapper (tools/test/test-setup.sh) runs it on each
# file a test leaves in its undeclared outputs, such as //app:pc21_test's
# picture, for the MIME type in test.outputs_manifest.
for attempt in 1 2 3; do
  apt-get update -q && apt-get install -y -q --no-install-recommends libegl1 curl ca-certificates file && break
  sleep 5
done
command -v curl >/dev/null && command -v file >/dev/null || fail "apt-get could not install curl, file and libegl1"
setsid nohup /run/flightsim/deadman >>/var/log/flightsim-deadman.log 2>&1 </dev/null &

# Chrome's libraries are Debian 12's and want glibc 2.36 or later; the
# glibc is the host's image's, ubuntu:24.04's 2.39.
glibc=$(getconf GNU_LIBC_VERSION | awk '{print $2}')
[ "$(printf '%s\n' 2.36 "$glibc" | sort -V | head -1)" = 2.36 ] || fail "glibc $glibc is older than 2.36"
# The rented GPU is not always the machine's first: /dev/nvidia3 alone
# on a machine of four.
ls /dev/nvidia[0-9]* >/dev/null 2>&1 || fail "no GPU in the container"

curl -fsSL --retry 3 -o /tmp/nativelink.tar.gz "@NATIVELINK_URL@" || fail "could not download NativeLink"
echo "@NATIVELINK_SHA256@  /tmp/nativelink.tar.gz" | sha256sum --check --quiet || fail "NativeLink's checksum does not match"
tar -xzf /tmp/nativelink.tar.gz -C /usr/local/bin nativelink || fail "could not unpack NativeLink"
touch /run/flightsim/ready
echo "ready after $SECONDS s"
