default:
    @just --list

# Run the Litepod client from the current directory.
[no-cd]
[positional-arguments]
lp *args:
    @"{{just_executable()}}" --justfile "{{justfile_directory()}}/apps/Justfile" lp "$@"

# Watch the Litepod client and restart the terminal UI on changes.
[no-cd]
tui:
    @"{{just_executable()}}" --justfile "{{justfile_directory()}}/apps/Justfile" tui

# Run all Litepod client tests.
[positional-arguments]
cli-test *args:
    @"{{just_executable()}}" --justfile apps/Justfile cli-test "$@"

# Run the UI and watch the API with Forge.
dev-forge:
    @"{{just_executable()}}" --justfile apps/Justfile dev-forge

# Build the API with the project toolchain.
[positional-arguments]
build-api *args:
    @"{{just_executable()}}" --justfile apps/Justfile build-api "$@"

# Build the API with Forge without starting the development servers.
[positional-arguments]
build-forge *args:
    @"{{just_executable()}}" --justfile apps/Justfile build-forge "$@"


[positional-arguments]
relay +args:
    cd apps/relay && cargo "$@"
