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

The survey and road tools report phase times when `EZFS_LAPS=1`.
To inspect an action with a sampling profiler, build the tool with debug symbols.
Compare the output files before and after a change to the tool.
