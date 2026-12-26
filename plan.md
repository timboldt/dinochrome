# Dinochrome plan

What to build next, in order, and why. For what the game is, how to build it and how the code is laid out, see [README.md](README.md).

## Direction

Dinochrome is a homage to *Bolo*, Jim Lane's 1982 Apple II game. The basics work; the next milestones add what made the original fun: digging into armored factories, chain-reaction explosions, and hunting by instruments. Code, art and text stay original. The aim is to recreate how it felt, not to copy its assets.

## Status

| Milestone | State |
| --- | --- |
| M1: maze, driving, wall collision | Done |
| M2: turret, gun, destructible factories | Done |
| M3: drones, factory guns, losing the game | Done |
| Step 0: tidy up | Done |
| Step 1: factories you dig into | Done |
| Steps 2 to 7 below | Not started |

There is no HUD, and a game lasts one level. Every game is level 1, so only the basic drone appears; the other three kinds exist but unlock at levels 2 to 4.

Some code comments mention M4 and M5. M4 (HUD, level progression) is now steps 4 and 5. M5 (sound, gamepad) is step 7.

## Reference: the 1982 game

Documented ([Wikipedia](https://en.wikipedia.org/wiki/Bolo_(1982_video_game)), [README of an unofficial PC port](https://github.com/begoon/bolo)):
- Each maze has six enemy bases, destroyed by hitting the center. They keep producing enemy tanks.
- Indicators show the direction of the bases, the player's position in the maze, and remaining fuel.
- Destroying a base refuels the player. Running out of fuel costs a tank.
- The player gets four tanks. Any collision with a shell, enemy, base or wall destroys one.
- The player picks a level (1-9) and a wall density (1-5).

Seen in a screenshot of the original:
- A base is a thick square shell of armor around a hollow chamber, with a small core in the middle. Shots leave bites in the armor.
- A base nearly fills the space between two walls. Enemies are tiny, and the maze is very open.
- A side panel shows the score, spare tanks, a long bar, a four-way panel with some quarters lit, a dial with two hands, and a box with a dot in it.

From players' memory, not confirmed by a source:
- The simplest enemies never fired or gave chase. They wandered, and hurt you if they bumped into you. (Wikipedia says all enemy tanks fire.)
- Explosions threw out tiny fragments that set off anything they touched, causing long chain reactions.

## Steps

One pull request per step. Merging to `main` deploys the live site, so every step must leave the game playable. Rules go in `dinochrome-core` with unit tests; `dinochrome-game` connects them to Bevy. The same seed and inputs must always play out the same way.

### 0. Tidy up
- Space both fires and dismisses the end screens, so a player who is still shooting can skip "UNIT LOST" unseen. Ignore input for about half a second after an end screen appears.
- Update the README, which still describes M2.

### 1. Factories you dig into
- Replace the factory's 100 hit points with a square of small armor chips around a hollow chamber and a core.
- A shell removes the chips around its exact impact point. Later shells can fly through the hole.
- Only a shell that reaches the core destroys the factory, and one is enough. Accurate fire is rewarded.
- Size: about 96 px across (44 now), armor 24 px thick, core about 12 px. Facing walls are 112 px apart, so this fits between them.
- Place factories only where maze corridors meet, and never where one would block the only way through.
- Drones route around a factory as if it were wall until it is destroyed, because at this size it fills its corridor.
- The factory keeps shooting and building drones until its core is hit, so digging in is a risk.
- Add a temporary level 0, where factories build no drones but still shoot, and start the game there while playtesting. Start at level 1 again before merging.
- **Tests:** chips never grow back; no shell passes through intact armor; every core can be reached; mazes stay winnable; level 0 builds no drones.

### 2. Drones that hurt to touch
- The basic drone loses its gun. It keeps wandering at random and never steers toward the player.
- Touching any drone destroys it and damages the tank. At present, drones and the tank pass through each other.
- Torpedoes, hunters and assassins keep their guns and behavior.
- **Tests:** the basic drone never fires; one bump does damage exactly once; nothing can bump the tank through a wall.

### 3. Cascading explosions
- Anything destroyed throws out small, fast fragments: a few from a drone, a storm from a factory core.
- A fragment destroys any drone it hits, which throws more fragments. Blowing up a factory in a crowd sets off a chain.
- Fragments don't take sides. They damage the tank and chip armor, but walls stop them, so cover matters.
- A drone that bumps the tank does not also hit it with its own fragments.
- Delay each secondary explosion slightly, so the chain visibly ripples outward.
- Fragments are tiny circles using the same exact collision checks as shells. Pixel-perfect collision is not a goal.
- Chains must end: fragments fly a short distance, each thing explodes once, and the number of live fragments is capped.
- Let the chain finish before showing "SECTOR CLEAR".
- **Tests:** a packed crowd chains; a spread-out one does not; walls block fragments; the same seed gives the same chain.

### 4. Instruments and fuel
- Add a side panel: score, tanks left, level, armor, fuel, direction of the remaining factories, hull and turret headings, and position in the maze.
- Driving burns fuel, and destroying a factory refills it. This rewards attacking over hiding.
- Flash the tank and drones when they are hit.

### 5. A full campaign
- Four tanks per game. Losing one respawns the player in the same maze, with factory damage kept.
- Six factories per maze (four now). Clearing them starts the next level, and mazes grow with the level.
- Choose the starting level (1-9) and wall density (1-5) on the menu. Low densities should be very open.
- Show a message from the Brigade after each sector. Score points for kills, with a bonus for long chains.
- Dying in the last factory's blast costs a tank but still clears the sector, unless it was the last tank.
- **Tests:** levels advance and reset correctly; nothing is left over between levels; mazes stay winnable at every size.

### 6. Balance
- Play every level with all four drone kinds. Tune fuel, chip size, fragment count and reach, and the limit of six live drones per factory.
- Check the browser frame rate on the largest maze during a long chain.

### 7. Sound and gamepad
- Sounds for armor chipping, the core exploding and low fuel. Browsers only allow audio after a key press, so start it when the player leaves the menu.
- Twin-stick controls.
- Keep the compressed web build under 6 MB.

## Deliberate differences from the original

- The tank survives several hits, and touching a wall is harmless.
- Factories shoot back at close range, to discourage parking next to them. Whether the original's did is unknown.

## Open questions

Each has a default to use until someone decides otherwise.

- **What happens when fuel runs out?** Default: lose a tank, as in the original.
- **How dangerous is a factory's explosion?** Default: up close it badly damages a healthy tank but doesn't destroy it.
- **What did the original's gauges mean?** Best guess: the bar is fuel, the lit quarters point toward bases, the dial shows hull and turret headings, and the dot is the player's position.
