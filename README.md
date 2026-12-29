# dinochrome

Live game: https://timboldt.github.io/dinochrome/

A top-down 2D tank game in Rust and [Bevy](https://bevy.org). You command a lone
hover tank in a large procedurally generated maze, hunting down the drone
factories hidden in it.

**Status: twenty levels, with a boss on level 10 and a worse one on level 20.** A procedurally generated maze, a tank that drives around
it and slides along its walls, a turret that aims independently of the hull, and a
gun. Scattered through the maze are factories that build drones, which hurt to touch even
when they have no gun. Shoot a hole through a factory's armor and hit the core to
destroy it. Destroy every factory and the next sector is bigger, with worse drones in
it. Level 10 is a single, much bigger factory. Beyond it the same drones come back, each with
a twist. Destroying the big factory on level 20
wins the game. You have four tanks, and each is lost when its armor or fuel runs out. See [`plan.md`](plan.md) for what comes next.

Each run generates a fresh maze and logs the seed it came from:

```
INFO dinochrome_game::maze: level 1, maze 33x25, density 0.339, seed 3932713291
```

That seed reproduces the maze exactly, so it is worth quoting in a bug report.

## Attribution

This game is inspired by Jim Lane's 1982 Apple II game *Bolo* (Synergistic
Software) and by the mood of Keith Laumer's *Bolo: Annals of the Dinochrome
Brigade*.

It is **not affiliated with or endorsed by** the Laumer estate, Baen Books, or
Synergistic Software. All code and assets in this repository are original; no
text, art, or audio has been copied from the 1982 game or from the books. This
is an homage rather than a port, and the design deliberately departs from the
original where the 1982 version was working around hardware limits.

## Controls

| Key | Action |
| --- | --- |
| `W` `A` `S` `D` | Drive the hull |
| Mouse | Aim the turret |
| `Left` `Right` | Turn the turret instead (tap to nudge, hold to swing) |
| Left click / `Space` | Fire (hold; the gun's cooldown is the rate limit) |
| Right click / `E` | Launch a missile (five to a tank) |
| `Left` `Right` | Choose how hard the game is (on the menu) |
| `G` | Show every enemy, and what it does (on the menu) |
| `Enter` / `Space` | Start (from the menu), or leave an end screen |
| `Esc` | Pause / resume |
| `Q` | Abandon the run (while paused) |
| `M` | Turn the sound off or on |

On a touch screen, a thumb on the left half drives, and one on the right half aims and
fires for as long as it is down. The menu has buttons, and a tap leaves an end screen.
To launch a missile, tap the button for it on the panel, aim with the right
thumb, and let go; a second tap on the button unloads it. The panel also has a button for pausing, and the pause screen has one for the
sound. In a phone's browser, add the page to the Home Screen to play without the
browser's bars.

The hull swings round to face the way it is driving, and backs up rather than
spinning when it reverses. The turret keeps its own bearing while the hull turns.

For testing, `Shift` with `Up` or `Down` on the menu changes the level a game starts at, and `Shift` with `T` starts it with eight tanks instead of four. Without a keyboard, tap the title five times for buttons that do the same.

The mouse and the arrow keys take turns with the turret: an arrow key takes it over,
and moving or clicking the mouse takes it back.

## Building

Rust stable, latest.

```sh
# Native — the fast dev loop.
cargo run

# Tests: engine-free logic plus a headless integration smoke test.
cargo test --workspace

# Lints, as enforced in CI.
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
```

### Web

The browser build is the primary deployment target, so it is built on every push
and never allowed to fall behind.

```sh
rustup target add wasm32-unknown-unknown
cargo install --locked trunk

trunk serve            # http://127.0.0.1:8080
trunk serve --release --address 0.0.0.0  # and from a phone on the same network
trunk build --release  # bundle in dist/
```

`trunk` downloads its own `wasm-bindgen` and `wasm-opt`; nothing else is needed.
The renderer targets **WebGL2**, not WebGPU, so the game runs in every current
browser rather than only the ones with WebGPU enabled.

Pushes to `main` build the bundle and publish it to GitHub Pages via
`.github/workflows/ci.yml`. Because Pages serves the site from a `/<repo>/`
subpath, CI passes `--public-url` so every emitted URL is correctly prefixed;
`trunk serve` locally uses the root and needs no such flag.

To enable deployment on a fresh clone: **Settings → Pages → Build and
deployment → Source: GitHub Actions**.

## Layout

```
crates/
  dinochrome-core/   engine-free simulation: grid math, maze gen, collision, LOS, A*
  dinochrome-game/   Bevy app: components, systems, rendering, input
assets/
index.html           canvas host and loading screen for the web build
```

`dinochrome-core` has **no Bevy dependency**, on purpose. Every rule that decides
what happens in the game lives there so it can be unit-tested headlessly, without
an `App` or a render context. It shares `glam` with Bevy, so `Vec2` crosses the
boundary without conversion.

The simulation runs on a fixed 60 Hz timestep and no simulation system reads a
variable frame delta, so gameplay is identical at any render frame rate. The one
exception is the camera, which is presentation and eases per second of real time.

Mazes are generated by carving a perfect maze with a recursive backtracker and
then knocking out whole wall segments at random until the requested density is met. The loops
that creates are the point: a loop-free maze makes a pathfinding enemy trivially
avoidable and its dead ends miserable to drive out of. Every open cell is
reachable from every other, by construction rather than by retrying.

Collision is a circle against the grid's squares, resolved one axis at a time,
which is where wall sliding and corner rounding come from. Long moves are split
into half-cell substeps, so nothing tunnels through a wall no matter how fast it
is going and callers never have to clamp a velocity.

Shells do not slide — they stop dead on the first thing they touch — so they get
their own routine, which solves for the impact point rather than stepping up to it.
That makes a shell exact at any speed, and it is why the design is free to make one
as fast as it likes.

Factories are buildings standing in open cells, so they are not part of the grid at
all: their footprints are handed to the collision layer alongside it. One is wide
enough to plug a corridor, so where they may stand is not a free choice — the
generator only places a factory where corridors meet and the rest of the maze does
not route through, which is what keeps every factory reachable and the level
winnable. Drones route around a factory as if it were wall until it is destroyed.

A factory has no hit points. It is a square of small armor chips around a hollow
chamber with a core in the middle. Each shell takes a bite out of the armor where it
lands, later shells can fly through the hole, and the first one to reach the core
destroys the factory. Shooting straight takes five to seven shells.

Leave the job unfinished and the armor grows back from the inside out. A hit also
frightens the factory into building drones faster, until it has been left alone for a
while.

Whatever is destroyed explodes, in a ring that takes a moment to spread. A ring sets
off any drone it touches, hurts the tank and eats armor, whoever started it, so a
factory going up in a crowd takes the crowd with it. Walls stop it. A powderkeg also throws
out pieces that explode where they come down.

Each thing in a chain scores more than the last: the second to go up is worth twice its
points, the third three times, and so on up to ten. Running into a drone scores nothing.
Every 10,000 points earns another tank, up to six.

Each tank carries five missiles, and every level starts with five again. They fly straight
and make an explosion that destroys a crowd of drones, or a bulwark, or opens up a factory's
armor. It does not hurt the tank, but whatever else it sets off still does. It leaves cores
alone: those take a shell. The boss's armor stands up to it far better than a factory's.

Fuel is always burning, twice as fast at top speed as standing still, and running dry
destroys the tank. A full tank lasts two minutes at top speed. Destroying a factory puts
half a tank back. Drones only earn fuel on the boss's level, 2% each. The panel on the right shows armor and
fuel. Its four lamps stand for the four quarters of the map around the tank: one is lit
while there is a factory that way, and the nearer the factory, the brighter the lamp.

## Licence

Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your
option.
