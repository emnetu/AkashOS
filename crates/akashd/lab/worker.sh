#!/bin/sh
# Starts a workspace's tools as they should be started, then with one thing different at a
# time: that they have to refuse. Runs where Docker runs, and needs the image that
# crates/akash-live/README.md builds.   sh worker.sh [IMAGE]
image=${1:-akash-pty}
n=worker-check
failed=0

clean() {
  docker rm --force $n
  docker volume rm $n-bridge $n-home $n-work $n-extra
} >/dev/null 2>&1

one() { # starts|refuses NAME OPTIONS...
  expected=$1
  name=$2
  shift 2
  clean
  docker run --detach --name $n --pull never "$@" "$image" >/dev/null
  tries=0
  until docker exec $n test -S /bridge/pty.sock 2>/dev/null || [ $tries -ge 60 ] ||
    [ "$(docker inspect --format '{{.State.Running}}' $n)" != true ]; do
    tries=$((tries + 1))
    sleep 0.5
  done
  state="$expected $(docker inspect --format '{{.State.Running}} {{.State.ExitCode}}' $n)"
  case $state in
    'starts true 0' | 'refuses false '[1-9]*) verdict='ok  ' ;;
    *) verdict=FAIL ;;
  esac
  [ $tries -lt 60 ] || verdict=FAIL
  [ "$verdict" != FAIL ] || failed=$((failed + 1))
  echo "$verdict  $expected: $name  [$(docker logs $n 2>&1 | tail -n 1 | sed 's/.*error: "\(.*\)".*/\1/')]"
}

all="--read-only --cap-drop=ALL --security-opt=no-new-privileges --pids-limit=2048
  --memory=1g --memory-swap=1g --network=$n --volume=$n-bridge:/bridge
  --volume=$n-home:/home/workspace --volume=$n-work:/work
  --tmpfs=/tmp:rw,exec,nosuid,nodev,mode=1777,size=512m"
without() {
  for option in $all; do
    case $option in "$1"*) ;; *) echo "$option" ;; esac
  done
}

docker network create $n >/dev/null
docker network create $n-other >/dev/null
# None of these options has a space in it, so they can be split at spaces.
# shellcheck disable=SC2046,SC2086
{
  one starts 'as it should be' $all
  one refuses 'system files that can change' $(without --read-only)
  one refuses 'ways to new privileges' $(without --security-opt)
  one refuses 'any number of programs' $(without --pids-limit)
  one refuses 'any amount of memory' $(without --memory)
  one refuses 'no network' $(without --network) --network=none
  one refuses "the computer's own network" $(without --network) --network=host
  one refuses 'two networks' $all --network=$n-other
  one refuses "Docker's usual privileges" $(without --cap-drop)
  one refuses 'a single privilege' $all --cap-add=NET_RAW
  one refuses 'the administrator' $all --user=0:0
  one refuses 'another account' $all --user=4321:4321
  one refuses 'another group' $all --group-add=0
  one refuses 'not being the first program' $all --init
  one refuses "the computer's own programs" $all --pid=host
  one refuses 'no way to AkashOS' $(without --volume=$n-bridge)
  one refuses 'no home' $(without --volume=$n-home)
  one refuses 'no folder' $(without --volume=$n-work)
  one refuses 'no /tmp of its own' $(without --tmpfs)
  one refuses 'a folder it may only read' $(without --volume=$n-work) --volume=$n-work:/work:ro
  one refuses 'one folder more' $all --volume=$n-extra:/keys
  one refuses "Docker's socket" $all --volume=/var/run/docker.sock:/var/run/docker.sock
}
clean
docker network rm $n $n-other >/dev/null
if [ $failed -ne 0 ]; then
  echo "Did not hold: $failed"
  exit 1
fi
echo 'Everything held.'
