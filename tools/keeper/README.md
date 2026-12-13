# GPU workers

Bazelisk calls `tools/bazel`. The wrapper starts the keeper for the GPU renderer.
The first remote action requests a worker. Local actions use the build queue.

| To inspect | Command |
|---|---|
| Worker state and credit | `bazelisk run //tools/keeper -- status` |
| Available hosts for the shared pool | `bazelisk run //tools/keeper -- offers` |
| Configuration flags | `bazelisk run //tools/keeper -- --help` |

The keeper writes its state, journal, and log under `~/.local/state/ezfs/keeper/`.
The keeper records the number of concurrent actions, the page time, and the CPU model of each rented host in `hosts` in the state directory.
A host rented in the last week counts with its recorded numbers. The keeper estimates the number for each other host.
The estimate is the minimum of a third of the CPU count, the GPU memory divided by 2 GiB, and the thread limit.
A host runs one action for each three CPUs. More actions exceed the CPU quota of the container, and the kernel stops it.
Each action that draws declares its maximum GPU memory in the execution property `gpu_mib`. The worker starts an action only when that memory is free.
The keeper gives each gallery action a lower priority than a test. The worker starts the queued tests first.
The work of a host without a recorded page time is its concurrent actions multiplied by its clock divided by 3 GHz.
The keeper ranks the offers within the price limit by work. It tries the cheaper of two equal offers first.
The work of a host with a recorded page time is its concurrent actions multiplied by the reference page time and divided by its page time.
The journal and `status` give the page time of the worker.

## The page time

The page time is the time from the start of Chrome to the settled picture of one scene on the scene page.
The keeper measures the page time on each rented host before it accepts the host.

- The kit is a gzip tar. It contains the pinned Chrome, its libraries, a server, the script `probe.sh`, and the site files that the scene fetches.
- `bazelisk build //tools/keeper:kit` makes the kit. The [kit tool](kit/main.rs) opens the scene with the software renderer and records each fetched file.
- `bazelisk test //tools/keeper:kit_test` runs the kit on the local machine with the software renderer. The test is manual. It does not check the page time.
- `tools/bazel` builds the kit with the keeper and keeps it in `~/.cache/ezfs/keeper/`. A keeper uses one kit for all its rentals.
- The keeper sends the kit to the host and runs [`probe.sh`](kit/probe.sh) there. The script starts the page three times, each time alone.
- The cold time is the time of the first start, when the driver has no compiled shaders. The warm time is the shortest later time.
- The keeper turns down a host for a week if the warm time is longer than `--max-page-ms`.
- The keeper also turns down a host if the page does not settle or if Chrome draws with a software adapter.
- The keeper does not rent a host whose CPU model was too slow on each host that it measured in the last week.

The measurement adds approximately 25 seconds to a rental.
The journal has a `worker <pool> up:` line for each rental. The line and `status` give the GPU model, its memory, the driver version, and the CPU model.
While actions run on the shared worker, the journal has a `load shared` line every 10 seconds. It gives the busy CPUs, the GPU use and memory, and the host load average.
Each `action shared finished` line ends with the last such values.
The service can outlive the build that starts it. The keeper detects a stalled worker and replaces it.
Keep the keeper active while other checkouts use it.

The shared pool rents only hosts with the driver of the gallery references. See [the reference driver](../../gallery/README.md#the-reference-driver).
Use `bazelisk run //tools/keeper -- offers` to count the offers for each driver.
The [configuration](src/main.rs) defines the driver, price limits, timeouts, and idle periods.
Pass keeper options through `EZFS_KEEPER_FLAGS`.
Follow the [generation and remote execution rules](../../CLAUDE.md#running) for a keeper change.
