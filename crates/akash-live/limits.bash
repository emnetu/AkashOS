# Every terminal reads this. It says why a program ended or couldn't start, when the programs
# in the folder together reached one of their limits. The kernel counts both.
akash_limits() {
    local group=/sys/fs/cgroup name count ended=0 refused=0 limit
    while read -r name count; do [ "$name" != oom_kill ] || ended=$count; done <$group/memory.events
    while read -r name count; do [ "$name" != max ] || refused=$count; done <$group/pids.events
    if [ "$ended" -gt "${akash_ended:=$ended}" ]; then
        read -r limit <$group/memory.max
        limit=$((limit * 10 / (1 << 30)))
        limit=$((limit / 10)).$((limit % 10))
        echo "A program was ended, because the programs in this folder together used up their" \
            "${limit%.0} GB of memory. To give them more, see akash --help."
    fi
    if [ "$refused" -gt "${akash_refused:=$refused}" ]; then
        read -r limit <$group/pids.max
        echo "A program couldn't start, because $limit programs and threads run in this folder already."
    fi
    akash_ended=$ended akash_refused=$refused
}
PROMPT_COMMAND="akash_limits; $PROMPT_COMMAND"