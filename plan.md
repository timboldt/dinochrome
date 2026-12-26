# Dinochrome: bring in the fun of the 1982 Bolo

**Where it stands:** PR #3 is merged, so `main` has the maze, combat, factories and drones. There is no HUD, and a run ends after one level.

**What the original had.** Sources confirm: six bases per maze, killed by hitting the center; indicators for base direction, maze position and fuel; destroying a base refuels you; four tanks per game; level 1-9 and wall density 1-5 chosen at the start. Your screenshot settles the factory: a thick square shell with a bite shot out of one corner, a hollow middle, and a small diamond core. It also shows a wide-open maze, tiny chevron drones and a side panel of instruments.

## 0. Tidy up
- Delete the merged `tb0802-combat` branch, locally and on GitHub.
- Fix Space skipping the end screens (it is also the fire key), and update the README, which still describes M2.

## 1. Factories you dig into (the centerpiece)
- Replace the factory's 100 HP with the screenshot's design: a square of chippable armor, a hollow chamber, and a small core in the middle.
- Each shell blasts out the chips around its exact impact point, and later shells fly through the hole.
- Only a shell that reaches the core destroys the factory, and one hit is enough. Accurate fire opens it quickly; scattered fire wastes time.
- Match the original's proportions: about 96 px across (44 today), armor 24 px thick, core about 12 px. That fits between our walls the way the original's does, so no special clearing is needed.
- Factories go only where maze corridors meet, and never where they would block the only way through.
- The defence gun and drone production keep working until the core goes, so digging in is a risk.
- The core goes up with a simple flash for now; step 3 turns it into the big one.
- **Temporary level 0 for playtesting:** factories build no drones, so you can dig in peace. Their guns still fire. The game starts there while we test this step.
- Before merging, the game goes back to starting at level 1, because merging deploys to the live site.
- Chip and hit rules go in `dinochrome-core`. Tests: chips never grow back, no shell skips through intact armor, every core can be reached, mazes stay winnable, and level 0 never builds a drone.

## 2. Drones that hurt to touch
- The basic drone loses its gun and never hunts you. It just wanders, as it does now, and hurts you if it bumps into you.
- A bump destroys the drone and takes a chunk of your armor. Today nothing happens when a drone touches you.
- Bumping any kind hurts; torpedoes, hunters and assassins keep their guns too.
- Level 1 becomes a gentler start: dodge or shoot the wanderers, and only factories fire at you.
- Tests: the basic drone never fires or steers toward you, one bump hurts you exactly once, and nothing can bump you through a wall.

## 3. Cascading explosions
- Anything that blows up throws out a burst of small, fast fragments. A drone throws a few; a reactor throws a storm of them.
- A fragment that hits a drone blows it up too, throwing more fragments, so a factory in a crowd sets off a chain.
- Fragments don't take sides: they hurt your tank too, and chip factory armor. Walls stop them, so cover matters. A drone that bumps you doesn't also hit you with its own fragments.
- A tiny delay before each secondary explosion lets you watch the chain ripple outward.
- No pixel-perfect collision: fragments are tiny circles using the same exact hit checks as shells.
- Chains always end: fragments fly a short distance, each thing explodes only once, and there's a cap on live fragments to protect browser speed.
- Your last shot can clear the sector, so let the chain finish before "SECTOR CLEAR" appears. If it kills you, you still lose a tank.
- Tests: a packed crowd chains, a spread-out one doesn't, walls block it, and the same seed gives the same chain.

## 4. Instruments: HUD, radar and fuel
- A side panel laid out like the original: score, tanks left, a long bar, a four-way panel, a dial, and a map box with a dot for you.
- My reading of it: the bar is fuel, the green quarters point toward factories, and the dial shows hull and gun headings. Ours adds armor and level.
- Driving burns fuel, and destroying a factory refills it. This rewards attacking over hiding.
- Flash the tank and drones when they are hit.

## 5. A proper campaign
- Four tanks per game: losing one respawns you in the same maze, with factory damage kept.
- Six factories per maze, and clearing them moves you to the next level.
- Pick starting level (1-9) and wall density (1-5) on the menu, with the low settings as open as the screenshot. Mazes grow with level.
- A message from the Brigade after each sector, and points for kills, with a bonus for long chains.
- Dying in the last factory's blast costs a tank but still clears the sector, unless it was your last tank.

## 6. Balance pass
- Play all four drone kinds, three of which have never appeared in normal play. Tune fuel, chip size, fragment count and reach, drone cap and browser frame rate.

## 7. Sound and gamepad
- Armor chipping, the reactor blast, a low-fuel alarm, and twin-stick controls.

## Kept different from the original
- Our own artwork and colors, inspired by the original but not copied, as the README promises. The screenshot stays out of the repo.
- You survive several hits, and touching a wall doesn't kill you. In 1982, either cost you a tank.

## Questions for you
- Is my reading of the bar, the green quarters and the dial right?
- Did the original factories shoot back? Ours do, and I'd keep that.
- Running out of fuel: lose a tank, as in the original, or crawl slowly? I suggest losing a tank.
- How dangerous should your own explosions be? I suggest a close reactor blast hurts badly but doesn't kill a healthy tank.
- What other moments do you remember enjoying?

One PR per step, with steps 0 to 3 first so you can try the digging, bumping and chain reactions early.

Sources: [Wikipedia](https://en.wikipedia.org/wiki/Bolo_(1982_video_game)), [README of an unofficial PC port](https://github.com/begoon/bolo)
