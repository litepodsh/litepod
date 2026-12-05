default:
    @just --list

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
