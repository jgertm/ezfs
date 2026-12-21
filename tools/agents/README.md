# Build profiles

The build queue records the wait and run times in `~/.local/state/ezfs/queue/log`.
Bazel records actions in the build profile. A queue wait does not count against the budget for an action.

1. List the build times for this checkout.

   ```sh
   python3 tools/agents/build_time.py --checkout "$(basename "$PWD")"
   ```

2. Check the five most recent profiles against the budget.

   ```sh
   python3 tools/agents/slow_actions.py --budget tools/agents/budget.json --checkout "$(basename "$PWD")" --last 5
   ```

3. Use `bazelisk aquery '<target>'` to find the command for a slow action.
4. Use `bazelisk info execution_root` to find its working directory.

## Build queue

`tools/bazel` gives each queued build one of two places. A place is for work on this machine.
Each second, the wrapper measures the CPU time of the Bazel server, the Bazel client, and their child processes.
It adds the time that their threads were ready to run without a CPU. A build on a loaded machine thus counts as the work that it requests.

| Condition | Result |
|---|---|
| Less than 0.5 core for 20 s | The build releases its place. The checkout lock stays. |
| More than 0.8 core for 3 s without a place | The build takes a ticket and waits for a place. It continues to work. |
| More than 4 cores for 5 s during that wait | The wrapper stops the action processes with `SIGSTOP` until the build has a place. |

- The timeout of a stopped action continues.
- The wrapper cannot stop the Bazel server. Loading and analysis continue.
- A build keeps its place if the wrapper cannot find the server process identifier or the child process lists in `/proc`.
- The next Bazel command in a checkout continues the processes that an interrupted wrapper left stopped.

A build that starts while another build has a place gets `--local_resources=cpu=HOST_CPUS*.5`.
Bazel reads this limit only at the start. A build that starts alone thus keeps all cores when a second build arrives.
A build that starts beside another build keeps half of the cores when the other build ends.
Set a different limit with `EZFS_QUEUE_CORES`. A `--local_resources=cpu=` option on the command line overrides the limit.

The queue log has one line for each build:

| Field | Meaning |
|---|---|
| `own` | Seconds of wait for another build in the same checkout |
| `waited` | Seconds of wait for a place |
| `held` | Seconds with a place |
| `gave` | Number of times the build released its place |
| `beside` | Seconds of work without a place |
| `stopped` | Seconds with stopped actions |
| `shared` | 1 if the build started beside another build, with half of the cores |
| `status` | Bazel exit status |

Set the limits with `EZFS_QUEUE_QUIET`, `EZFS_QUEUE_BUSY`, and `EZFS_QUEUE_HEAVY` (hundredths of a core) and `EZFS_QUEUE_IDLE` and `EZFS_QUEUE_PATIENCE` (seconds).
`//tools/agents:queue_test` runs the wrapper with a substitute for Bazel.

## Build flags

A flag that changes the configuration builds the full graph again and copies each output from the disk cache.

- Do not use `-c opt` for an ordinary build or test. Use it only for a release or a timing run.
- Do not use `--renderer=software` for an ordinary test. Use it only without worker access.
- Use the same flags for each command in a work session.

## Tool profiles

The survey, road, tree, habitat, and land tools report phase times when `EZFS_LAPS=1`.
To inspect an action with a sampling profiler, build the tool with debug symbols.
Compare the output files before and after a change to the tool.
