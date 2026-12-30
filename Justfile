# Every check for kuid but sign-off and Windows. `desk` runs the desk's; GitHub's `lint` job runs both.
lint: && window
    scripts/hygiene.sh
    cargo fmt --all --check
    cargo clippy --all-targets --locked -- -D warnings
    cargo clippy --all-targets --locked --features kuid-desktop -- -D warnings
    cargo clippy --all-targets --locked --features kuid-desktop,kuid-gpu -- -D warnings
    cargo test --locked --features kuid-desktop
    cargo test --locked --features kuid-desktop,kuid-gpu

# Open an empty window on a virtual display, with no daemon and no graphics card, answer a
# prompt in it by typing, close it, and leave when the input closes.
window:
    cargo build --locked -p kuid --features kuid-desktop
    scripts/window.sh target/debug/kuid

# What ships: the GPU renderer, optimised.
build:
    cargo build --release --locked -p kuid --features kuid-desktop,kuid-gpu

# The desk: built to a component, held to the kit's check, and its pages drawn in both themes.
desk:
    cargo fmt --manifest-path desk/Cargo.toml --check
    cargo clippy --manifest-path desk/Cargo.toml --target wasm32-wasip2 --locked -- -D warnings
    cargo clippy --manifest-path desk/Cargo.toml --all-targets --locked -- -D warnings
    cargo test --manifest-path desk/Cargo.toml --locked
    cargo test -p kuid --features kuid-desktop --locked desk::
    cargo build --manifest-path desk/Cargo.toml --target wasm32-wasip2 --release --locked
    scripts/component.sh desk/target/wasm32-wasip2/release/desk.wasm

# The desk in kuid, and the cards that ask before a file is opened in another program and before the
# window closes, each in light and dark, saved in a folder.
desk-pictures folder="target/desk":
    cargo build --locked -p kuid --features kuid-desktop
    scripts/desk.sh target/debug/kuid {{folder}}

# A picture of each of the front door's questions in kuid, saved in a folder.
door-pictures folder="target/door":
    cargo build --locked -p kuid --features kuid-desktop
    scripts/door.sh target/debug/kuid {{folder}}
