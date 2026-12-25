# Every check but the sign-off and the Windows build, which their own workflows hold.
lint: && window
    scripts/hygiene.sh
    cargo fmt --all --check
    cargo clippy --all-targets --locked -- -D warnings
    cargo clippy --all-targets --locked --features kuid-desktop -- -D warnings
    cargo clippy --all-targets --locked --features kuid-desktop,kuid-gpu -- -D warnings
    cargo test --locked --features kuid-desktop
    cargo test --locked --features kuid-desktop,kuid-gpu

# Open an empty window on a virtual display, with no daemon and no graphics card, answer a
# prompt in it by typing, and leave when the input closes.
window:
    cargo build --locked -p kuid --features kuid-desktop
    scripts/window.sh target/debug/kuid

# What ships: the GPU renderer, optimised.
build:
    cargo build --release --locked -p kuid --features kuid-desktop,kuid-gpu
