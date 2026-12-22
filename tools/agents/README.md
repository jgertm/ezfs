# Build profiles

[`tools/bazel`](../bazel) saves the profile of each build, test, and run in `~/.local/state/ezfs/profiles`.
It deletes a profile after seven days. A wait does not count against the budget for an action.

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

## Build flags

A flag that changes the configuration builds the full graph again and copies each output from the disk cache.

- Do not use `-c opt` for an ordinary build or test. Use it only for a release or a timing run.
- Use the same flags for each command in a work session.

## Tool profiles

The survey, road, tree, habitat, and land tools report phase times when `EZFS_LAPS=1`.
To inspect an action with a sampling profiler, build the tool with debug symbols.
Compare the output files before and after a change to the tool.
