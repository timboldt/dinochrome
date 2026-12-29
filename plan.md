# Dinochrome plan

What to build next, in order, and why. For what the game is, how to build it and how the code is laid out, see [README.md](README.md).

## Direction

Dinochrome is a homage to *Bolo*, Jim Lane's 1982 Apple II game. The basics work; the next milestones add what made the original fun: digging into armored factories, chain-reaction explosions, and hunting by instruments. Code, art and text stay original. The aim is to recreate how it felt, not to copy its assets.

## Status

| Milestone | State |
| --- | --- |
| M1: maze, driving, wall collision | Done |
| M2: turret, gun, destructible factories | Done |
| M3: drones, factory guns (since removed), losing the game | Done |
| Step 0: tidy up | Done |
| Step 1: factories you dig into | Done |
| Step 1b: mazes without stray posts | Done |
| Step 1c: a tank with a front, finer turret control | Done |
| Step 1d: mouse aiming | Done |
| Step 1e: factories that fight back | Done |
| Step 2: drones that hurt to touch | Done |
| Step 3: cascading explosions | Done |
| Step 4: instruments and fuel | Done |
| Step 5: a full campaign | Done |
| Step 5b: a bigger drone roster | Done |
| Step 5c: a gallery of enemies | Done |
| Step 5d: homing missiles | Done, saved for the second lap |
| Step 6: balance | Done |
| Step 7: a boss, and a second lap | Started |
| Step 8: sound | Done |
| Step 8b: difficulty | Done |
| Step 8c: fuel as a clock | Done |
| Step 8d: missiles for the player | Done |
| Step 9: touch screens | Done |
| Step 10 below | Not started |

For testing, Shift with up or down on the menu changes the starting level, and Shift with T starts with eight tanks. The menu does not mention either. Drone kinds arrive on the levels listed in step 5b.

Some code comments mention M4 and M5. M4 (HUD, level progression) became steps 4 and 5. M5 (sound, gamepad) is steps 8 and 10.

## Reference: the 1982 game

These notes describe how the original behaves, from three sources: [Wikipedia](https://en.wikipedia.org/wiki/Bolo_(1982_video_game)), a screenshot, and studying a copy of the Apple II disk by reading the program and running it in an emulator. They cover behavior only. **None of the original's code, art, sound, text or data tables belongs in this repo**, and neither do the disk image or a disassembly. Work from these notes, not from the disk.

Times are approximate: the original runs at about 14 frames per second, slower when the screen is busy.

**Bases (our factories)**
- Each maze has six. A base is a thick square of armor around a hollow chamber with a small core, and nearly fills the space between two walls.
- Shells don't remove armor directly. They burst where they hit, and the burst eats the armor it covers. A burst that touches the core destroys the base.
- Armor grows back from the inside out. Fully stripped armor is nearly whole again in about 25 seconds.
- Bases have no guns. When its armor is damaged, a base builds drones faster, then gradually calms down.
- New drones leave from the core, out through the armor. At most 31 are alive in the whole maze, and it is usually close to that.
- A destroyed base keeps setting off explosions around itself for almost two seconds.

**Enemies**
- They have two behaviors, wandering and chasing, each at five speeds. The fastest match the tank's top speed.
- There are six shapes, and each shows a drone's behavior and rough speed at a glance.
- Higher levels bring faster drones, more chasers and slightly quicker firing.
- Level 1 has only slow wanderers. They can fire, but very rarely: about 30 of them fired 11 shots in five minutes.
- Chasers first appear at level 2, and follow the player only within about four maze cells.
- Drones shoot only when facing the player with a clear line of fire. Chasers are no more eager to fire than wanderers on the same level, but line up far more shots.

**Collisions and explosions**
- Touching anything (wall, base, enemy, shell or explosion) destroys the tank.
- An explosion is an expanding, sparkling ring. Anything it touches also explodes, which is where the chain reactions come from. Walls don't stop it.
- In a test, destroying a base with 12 drones close around it took about 8 of them with it.

**Mazes**
- 61 by 58 cells, many times the size of ours. Walls are thin and sit on the edges between cells, so there are no free-standing posts.
- A random walk carves paths until every cell is connected. Extra walls are then removed at random. Depending on the density setting, 18% to 40% of the walls remain.

**Driving**
- Key presses step through five speeds, forward or reverse, and the tank keeps rolling until told otherwise.
- The hull turns in 45° steps and carries the gun with it. Separate keys turn the gun.

**Fuel, lives and instruments**
- Fuel burns in proportion to speed. A full tank lasts about four minutes at top speed.
- Destroying a base refills about 30% of the tank, and destroying a drone well under 1%. Running out costs a tank.
- The player gets four tanks, and picks a level (1-9) and wall density (1-5). Clearing a maze starts another at the same level.
- The side panel shows the score, spare tanks, a fuel bar, four quarters that light up toward the remaining bases, a dial with one hand for the gun's direction, and a box with a dot for the player's position in the maze.

## Steps

One pull request per step. Merging to `main` deploys the live site, so every step must leave the game playable. Rules go in `dinochrome-core` with unit tests; `dinochrome-game` connects them to Bevy. The same seed and inputs must always play out the same way.

### 0. Tidy up (done)
- Space both fires and dismisses the end screens, so a player who is still shooting can skip "UNIT LOST" unseen. Ignore input for about half a second after an end screen appears.
- Update the README, which still describes M2.

### 1. Factories you dig into (done)
- Replace the factory's 100 hit points with a square of small armor chips around a hollow chamber and a core.
- A shell removes the chips around its exact impact point. Later shells can fly through the hole.
- Only a shell that reaches the core destroys the factory, and one is enough. Accurate fire is rewarded.
- Size: about 96 px across (44 now), armor 24 px thick, core about 12 px. Facing walls are 112 px apart, so this fits between them.
- Place factories only where maze corridors meet, and never where one would block the only way through.
- Drones route around a factory as if it were wall until it is destroyed, because at this size it fills its corridor.
- The factory keeps building drones until its core is hit, so digging in is a risk. (It also had a gun at first, removed after playtesting.)
- Add a temporary level 0, where factories build no drones but still shoot, and start the game there while playtesting. Start at level 1 again before merging.
- **Tests:** chips never grow back; no shell passes through intact armor; every core can be reached; mazes stay winnable; level 0 builds no drones.

### 1b. Mazes without stray posts (done)
- Thinning used to remove single wall blocks, which left lone posts and walls with missing corners.
- Instead, remove whole wall segments between corners, then any post with no wall attached.
- Measure density by the segments kept. Level 1 keeps 34%.
- Keep the maze size. Bigger mazes and the density choice belong to step 5.
- **Tests:** no lone posts or missing corners; every cell is reachable; factories still fit; the same seed gives the same maze.

### 1c. A tank with a front, and finer turret control (done)
- Driving stays as it is: hold WASD to go that way, release to stop.
- The hull gets a visible front and swings to line up with its travel. Movement never waits for the swing.
- When reversing, the hull backs up rather than spinning around, so it never swings more than 90°.
- The turret ignores the hull's turning and keeps its bearing. Left and Right arrows turn it counter-clockwise and clockwise while held, replacing arrows that point it directly.
- Each turn starts slowly and builds to full speed in about a third of a second, so a tap nudges the turret and holding swings it.
- Playtesting ruled out two alternatives: a turret that turns with the hull, as in the original, and arrows that point it directly.
- Drones keep their current aiming.
- **Tests:** reversing doesn't spin the hull; the arrows turn the right way; a tap moves the turret under 2°; the turret keeps its bearing when the hull turns.

### 1d. Mouse aiming (done)
- The turret tracks the pointer at its normal turning speed, and clicking fires. Pressing an arrow key returns to keyboard aiming, and moving or clicking the mouse takes over again.
- Touch controls can build on it later.
- **Tests:** the turret keeps tracking the pointer while the tank and camera move; keyboard and mouse never fight over it.

### 1e. Factories that fight back (done)
- Armor grows back slowly from the inside out, so digging has to be finished rather than nibbled at. This replaces step 1's rule that chips never come back. A hit pauses the growth for a moment, so steady fire always gets through.
- The factory's gun is already gone: playtesting found it made the game far too hard. Drones are its only defence.
- A hit on the armor makes the factory build faster for a while, down to a quarter of its usual interval, before it calms down. It may also go up to four drones over its usual limit of six, so that a factory already at its limit still reacts.
- Chips never grow back into a space the tank or a shell occupies, or into the hollow chamber.
- **Tests:** stripped armor returns to exactly its original shape and no further; steady aimed fire always beats regrowth; a hit shortens the build interval and it recovers.

### 2. Drones that hurt to touch (done)
- The basic drone loses its gun. It keeps wandering at random and never steers toward the player. (The original's could fire, but so rarely that players remember them as unarmed.)
- Touching any drone destroys it and takes half of the tank's 100 hit points, so the second bump is fatal.
- A factory doesn't build a drone on top of the tank if it has another way out.
- Torpedoes, hunters and assassins keep their guns and behavior.
- Give each kind its own original shape, so players can read the danger at a glance.
- **Tests:** the basic drone never fires; one bump does damage exactly once; nothing can bump the tank through a wall.

### 3. Cascading explosions (done)
- Anything destroyed sets off an explosion: a ring of sparks that expands quickly and fades. A drone makes one. A factory core sets off a series of them around itself for a second or two.
- Anything a ring touches is hit in turn. A drone explodes, so blowing up a factory in a crowd sets off a chain.
- Explosions don't take sides. They damage the tank and cut a circle out of a factory's armor, exactly as wide as the ring. Standing armor shields the core from that same explosion, so it takes a second one to destroy it.
- Drones use the whole width of a corridor, and the kinds that hunt drive straight at a tank they are close to, so hugging a wall is not a safe place.
- Unlike the original, walls block them, so cover matters.
- A drone that bumps the tank does not also hurt it with its own explosion.
- Because rings take time to expand, chains visibly ripple outward.
- Rings are circles checked with exact geometry. Pixel-perfect collision is not a goal.
- Chains must end: each thing explodes once, and one explosion hurts any one target at most once.
- Let the chain finish before showing "SECTOR CLEAR" or "UNIT LOST". Being destroyed by the last explosion costs that tank.
- **Tests:** a packed crowd chains; a spread-out one does not; walls block explosions; the same seed gives the same chain.

### 4. Instruments and fuel (done)
- Add a side panel: level, armor, fuel, direction of the remaining factories, and position in the maze. (Step 9 made it simpler. It had a dial for the hull and turret headings at first, removed after playtesting: the tank already shows them.) Score and tanks left join it in step 5, when there are such things.
- Driving burns fuel in proportion to speed: four minutes at top speed. Destroying a factory refills 30% of it, and each drone 1%, but not one that the tank ran into. This rewards attacking over hiding. (Changed in step 8c.)
- Flash the tank and drones when they are hit.

### 5. A full campaign (done)
- Four tanks per game, counted on the panel. Losing one respawns the player in the same maze, with factory damage kept, away from drones and factories. (Done)
- Factories build faster with the level, from a drone every 6.5 seconds to one every 3.5, and may have more of them alive. (Done)
- Six factories per maze. Clearing them starts the next level with a fresh tank, and mazes grow with the level, from 16 × 12 cells to 32 × 24 at level 9. (Done)
- Show the score on the panel. (Done)
- A bonus tank every 10,000 points, up to six tanks. (Done)
- Choose the starting level (1-9) and wall density (1-5) on the menu. The densities keep from 18% to 42% of the walls. (Done, but in step 8b the choice of walls went away again and the choice of level was hidden.)
- Make one thing worse at a time: a new kind of drone arrives, rare at first, or a factory may have one more alive, which happens on levels 2 and 7. (The kinds that arrive on levels 2 and 7, swarmers and sappers, have no guns and do not hunt.) (Done)
- Show a message from the Brigade after each sector, with its numbers. Score points for kills, with a bonus for long chains: the second kill in a chain is worth twice its points, the third three times, up to ten. (Done)
- Dying in the last factory's blast costs a tank but still clears the sector, unless it was the last tank. (Done)
- **Tests:** levels advance and reset correctly; nothing is left over between levels; mazes stay winnable at every size.

### 5b. A bigger drone roster (done)
Eight kinds of drone, with one new kind on each level from 1 to 8. Level 9 mixes them all. Each must be recognizable at a glance and make the player play differently. If two feel the same in playtesting, one goes. All names, shapes and colors are our own.

1. **Drifter:** wanders, unarmed.
2. **Swarmer:** tiny, fast and fragile, unarmed, built in groups of three. Feeds chain reactions. A bump costs 20 hit points instead of 50, and a group counts as one toward the factory's limit of live drones.
3. **Lancer:** wanders until it sees the player, then homes in to ram, weaving to be harder to hit. No gun.
4. **Powderkeg:** drifts harmlessly until shot, then makes a huge explosion, wider than a factory's, and throws out eight pieces at random that explode where they land or hit something. All of these cut armor, but the pieces cannot destroy a core, so one shot never finishes a factory.
5. **Hunter:** drives at the player and shoots.
6. **Bulwark:** slow, armed, takes many hits and blocks a corridor. It survives a single drone's explosion, but not a factory's.
7. **Sapper:** unarmed. Wanders, dropping mines behind it. A mine is dark and blinks only now and then. It goes off when the tank drives over it, and can be shot or set off by any other explosion. Drones do not set mines off. It lays them just too far apart to set each other off, and none right beside the tank. A mine stays until something sets it off. Sappers stop laying at 120, so that a long level does not fill up.
8. **Assassin:** armed, and always finds a route to the player.

All eight are built.

Saved for later, if these leave a gap:
- **Warden:** now part of the boss level, in step 7.
- **Shade:** nearly invisible until it is close.

Dropped: the **Mender**, a drone that repaired factories. Armor already regrows and a factory already speeds up when hit, so it would have added little.

- **Tests:** each kind first appears at its level; a lancer homes only on what it sees; a powderkeg sets off a crowd; a mine goes off once, under the tank or in another explosion, and there are never more than the limit; no kind gets stuck in a maze.

### 5c. A gallery of enemies (done)
A page of the main menu, opened with G, that shows every kind of drone, with its name, what it does, what it is worth and the level it first appears on. Mines and factories get an entry too. It uses the same pictures and numbers as the game, so it can never be out of date.

- **Tests:** every kind of drone is on it; it opens from the menu and goes back there, and never starts a game.

### 5d. Homing missiles (done, saved for the second lap)
- Built for assassins, then taken away again in step 6. In the maze most were fired from close up, just round a corner, where a missile has no room to bend. That made it a bullet the player could shoot down. No drone fires them until step 7.
- A missile bends its path toward the tank, too sharply to sidestep. The answers are to shoot it down or get behind a wall: it loses sight of the tank round a corner, and runs out of range like any shell.
- The player can shoot one down. It has a look of its own.
- **Tests:** it turns no faster than its limit; a tank that only sidesteps is caught; walls stop it.

### 6. Balance
- Aim for difficulty that rises in a straight line from level 1 to level 9, with no sudden jumps. Expect players to get better with practice, so judge the slope and not one game.
- Play every level with all the drone kinds. Tune fuel, armor regrowth, chip size, explosion size and speed, and the limit on live drones per factory (three on level 1, four from level 2, five from level 7).
- Powderkegs scatter shrapnel, in place of smaller explosions nearby, so that shooting one from close by is a risk. (Done)
- Check the browser frame rate with plenty going on. (Done: a steady 60 frames a second in Chrome, even in a debug build, with many drones and explosions.)
- The first playtest of all nine levels lost this many tanks on each, on average: 0.3, 1.0, 1.5, 0.1, 0.8, 1.0, 0.8, 1.5, 4.25. The goal is a steady rise to about 2.5 on level 9.
- First pass (done): level 3 gentler, levels 4 to 7 harder, level 9 gentler. Factory armor takes five to seven shells head-on instead of four, the tank's shells go a third further, bonus tanks come half as often, and assassins fire bullets again. Playtest all nine levels again.
- Notes from that playtest: hunters are really tough, bulwarks are tough until you learn them, swarmers are about right, powderkegs help the player as much as they hurt, and level 9 had too many mines. Level 9 now builds half as many sappers, and a simulated game has about 50 mines after a minute instead of 135.
- Decided: no faster drones on higher levels, and no fatal bumps, at least on the first lap. After this step level 9 costs about 2.5 tanks, which was the goal.
- A full game on normal, watched from start to finish: levels 1 to 4 cost nothing and only piled up bonus tanks, levels 5 to 9 used them up again, and the boss fell to the last tank, with 90,000 points. So levels 2 to 4 now build a drone every five seconds, as level 5 does, and have four alive for each factory. Their drones have no guns, so numbers are what makes them harder. Everything else stays. (Done)

### 7. A boss, and a second lap
Level 10 is a boss: a single factory, fiercely guarded. Clearing it earns a tank and starts a second lap, where levels 11 to 19 bring the same drones back in the same order, each with a twist. The boss comes back on level 20, and beating it there wins the game.

**The boss**, in four PRs:
1. **The factory and its clearing.** (Done)
   - It is three cells across, twice as wide as an ordinary factory, with armor a third thicker and a big core that takes eight hits. The only way to survive near it is to keep moving round it, so shots land all over the armor. Shells take a much bigger bite out of it than out of an ordinary factory, so that they add up to a hole all the same. With twice the armor and the usual bite they never did, and a powderkeg was the only way in. The core turns from amber to red as they land. One explosion counts as one hit.
   - It stands in the middle of a clearing 21 cells across, wider than the screen, with nowhere to hide. The rest of the maze surrounds it, and the player starts there.
   - Destroying it brings up a screen for winning the game, which leads back to the menu.
   - It builds a drone every three and a half seconds and may have six alive. A hit doubles its rate and lets it have two more, but never more than that, and its armor grows back four times slower than usual. The first version had 12 drones, one every two seconds, and a core that took ten hits. In the first playtest that was hopeless.
   - No sappers and no powderkegs: both blow holes in armor, so they would do the player's work. While the boss still built powderkegs, waiting for one to drift close was the best way to win.
2. **The Wardens.** (Done) Living shields without guns, which play defense as in basketball. Driving into one costs a bump, which destroys it, and one blowing up close by hurts. The boss has one at a time. When it loses that, the next thing it builds is one of the other kind, so blowing one up buys a few seconds and costs the boss a drone.
   - **The keeper**, steel gray, comes first. It goes round the boss on a ring of its own, always heading for the side the player is on, and never leaves it. It takes ten shells, and is slow enough to outflank from a fair way off.
   - **The marker**, white, comes out to meet the player. It stays between them and the boss, close in front of them, and every few seconds makes a lunge that stops short. It is slower than the tank, takes five shells, and does not leave the clearing.
   - At first there were two at once. Side by side on the ring they made one obstacle, and one exploding set off the other. One of each kind, together with the missiles, made it nearly impossible to shoot into a hole in the armor.
3. **The launcher.** (Done) The boss is the only factory with a gun: fast homing missiles, whenever it can see the player. They fly in on a curve, from one side and then the other, so they have to be led to be shot down. Close to the player they stop steering and fly straight on, so holding still gets you hit and a late sidestep does not. In playtests, missiles that steered all the way were too hard, even at a slower rate. Their range takes them right across the clearing and into the maze, so a doorway is no shelter. The armor grows back when it is left alone, so each missile is a choice between shooting it down and shooting the armor. The more of the core is gone, the faster it fires, up to half as fast again, so the end of the fight is the worst of it. (On both bosses.)
4. **The reward.** (Done) A string of explosions that goes on for three seconds, and a shock wave that sweeps the clearing and destroys everything in it but the player, who cannot lose a tank any more. It is worth 5,000 points, ten times a factory. It also earns a bonus tank for the second lap.

**The second lap**, one twist to a PR so that each can be judged by itself
- **The road there.** (Done) Levels 11 to 19 use the same mixes of drones as levels 1 to 9, built as fast and in the same numbers as on level 9. A kind without its twist yet is as it was on the first lap. A drone with a twist carries a white light in the middle.
- **Drifters.** (Done, from level 11) Drawn toward the player: at six corners in ten they take the way that leads nearer, and otherwise they wander. They have no other way of attacking, but there is no more ignoring them.
- **Swarmers.** (Done, from level 12) When one of a group is destroyed, whatever is left of it splits up, goes round the player on both sides, and comes in from there. Shooting one takes the whole group with it more than half the time, so a careless shot is a gamble. A missile, or a shot while they are bunched up, is the answer. The whole swarm is drawn toward the player as well. Once stirred up they turn bright magenta and buzz, so that it is clear what the shot has done.
- **Lancers.** (Done, from level 13) They see twice as far, ten cells instead of five, so any long, straight corridor is one that a charge may come down. They are also faster than the player's tank, so there is no driving away from one. Between charges they are drawn toward the player. The player's gun still reaches further, and a wall still stops them. If that turns out too easy, one that misses could wheel round and charge again at once.
- **Share.** (Done) On the level where a twist is new, its kind makes up at least one drone in five. At one in twelve, as level 3 had it, the new lancers were too rare to matter, so level 3 now has twice as many too.
- **Powderkegs.** (Done, from level 14) Drawn toward the player like the drifters, and half as fast again as they were, though the tank is still more than twice as fast. Shooting one close by is as dangerous as ever, so they have to be dealt with from a distance. Leading one to a factory works in principle, but playtesting found it too hard with drifters about.
- **Hunters.** (Done, from level 15) They fire missiles that find their own way through the maze, in place of bullets. A missile is a little faster than the tank and good for fourteen cells, so there is no hiding from it or outrunning it. Shoot it down, or sidestep it at the last moment: it does not get a second go.
- **Bulwarks.** (Done, from level 16) A shield on the front halves what a shell does, so it takes ten shots head-on and still five from the side or behind. The shield turns slowly to face the player, so in the open the tank can get round it. Missiles ignore it. It does not stop shells altogether, because a bulwark fills a corridor and a player in a dead end needs a way out.
- **Sappers.** (Done, from level 17) Their mines are buried: all that shows is the light, for a moment every two seconds. Each lays far fewer, because many mines were annoying long before they were hard, and they are drawn toward the player.
- **Assassins.** (Done, from level 18) They no longer ram. They find the player as before, but then keep about four cells away, move from side to side, and fire the hunters' missiles in place of bullets. So this is the one the player has to go after. At first they had missiles as well as bullets and still charged. That was too hard, mostly because of the ramming.
- **The hornets' nest.** (Done, from level 19) Hitting a swarmer also stirs up every other swarm within six cells. They all come round the sides, even if the first swarm was destroyed outright. There they are also faster than the tank. Level 19 has a mix of its own: three drones in seven are swarms, and the rest are mostly lancers, with few hunters and assassins and no bulwarks. Each factory may have five drones alive, as on the levels before. With six, a good player lost a tank for every factory on normal, which is six for the level. This took several tries. With a lot of assassins nobody noticed the swarms, with hardly anything else about it was far too easy, and with eight drones to a factory there was no getting near one. Not sooner, because it punishes even a perfect shot.
- **First playtest of the whole lap**, on normal by a player of moderate skill. Tanks lost on level 10: 2.5. On levels 11 to 19: 0.6, 0.7, 1.6, 1.2, 2+, 2.0, 3.5, 4+ and 4+. Level 20 was quite easy.
- **The last boss.** (Done, on level 20) What it builds has its twists, and it has both Wardens at once.
   - The first version was easier than level 10. The way to beat a boss is to circle it in one direction, which leaves every missile behind and slowly wears a hole in the armor. A simulated player that does so lost no tanks at all on level 20, and 1.1 a fight on level 10.
   - So about half of its missiles, the pink ones, aim ahead at where the tank is going to be. The others still aim at the tank. Level 10 only has the others, so circling still works there.
   - Its core takes 12 hits instead of 8, and it replaces a lost Warden in 8 seconds instead of 15. An unguarded boss is a hole and a core away from losing, which takes a good player five seconds or so. At three and a half seconds there was hardly a gap to shoot through.
   - It has four drones alive instead of six. Assassins are among them, to keep the player from stopping to shoot, but no hunters: with the homing missiles of both, a simulated player had no time to shoot at anything else.
   - The simulated player that circles now loses 1.7 tanks a fight, half as many again as on level 10.
   - Swarms do not stir each other up there.
- **Showing it:** a drone with a twist needs to look a little different, so that it is a fair warning.
- **Tests:** level 10 has one factory and can be won; a Warden stays by the boss; each twist starts at its level and not before.

### 8. Sound
All sounds are made in code, from tones and noise. There are no recordings, so they add next to nothing to the download, and nothing is borrowed from anywhere. In two PRs:
1. **The essentials.** (Done) Firing, chipping armor, hitting the boss's core, hurting a drone, being hurt, and explosions that are longer and deeper the bigger they are. The small ones that follow a big one are a low rumble. Things far from the tank are quieter. There is a limit to how many sounds play at once, and to how soon each may repeat. `M` turns the sound off and on. Browsers only allow audio after a key press or a click, so the page switches it on then.
2. **Warnings and rewards.** (Done) A missile on its way, low fuel, a bonus tank, clearing a sector, losing the game, and a fanfare for beating the boss.

Keep the compressed web build under 6 MB.

### 8b. Difficulty
Left and right on the menu choose between very easy, easy, normal, hard and very hard. (Done)
- Only the game's clock changes: 0.67 on very easy, 1 on easy, 1.5 on normal, 2.25 on hard and 3.375 on very hard. Each is half as fast again as the last, so every step feels as big as the one before. Very hard is something that even the best player should not be able to beat. Everything speeds up together, the player's tank included, so all the distances and proportions that have been balanced stay as they are, and only the time to react changes. Menus and end screens keep their normal speed.
- Below normal the player's tank does not slow down with the rest: its driving, turret, gun and fuel keep the pace they have on normal. A slow tank in a slow world was easy, but it dragged. So on easy the tank is 1.5 times as fast as before compared with everything else, and on very easy 2.25 times. A simulated player that attacks every factory loses 1.5 tanks for each on level 17 on normal, 0.6 on easy and 0.45 on very easy. If easy turns out too gentle, speed up its clock (to 1.2, say) rather than slow the tank down.
- Tests and simulated players run on normal, where nothing is scaled.
- At first these were 0.8, 1, 1.33 and 1.5. Then a good player beat the first ten levels on very hard, and a beginner beat them on normal. So the old normal became easy, and the old very hard became normal. Everything measured or playtested on "normal" before that is what is now easy. Very easy came later, for the last levels of the second lap.
- The simulation still advances in the same fixed steps, from 40 to 202 a second. That does not divide evenly into a screen's frames, so whatever moves is drawn between its last two positions.
- The choice of walls is gone. Playtesting showed that 3, the usual one (34% of the walls), is ideal, so every maze uses it.
- Games start at level 1. Choosing another level is now a hidden feature for testing.

### 8c. Fuel as a clock
Playtesting showed that fuel does nothing: a level hands out over eleven minutes of driving at top speed. Its job is to keep the player attacking, so that nobody can wander about, or farm drones for bonus tanks, without trying to finish the level.
- A full tank lasts about two minutes at top speed. Standing still burns half as much, not nothing.
- Destroying a factory gives back a minute's worth. Drones give back nothing.
- On the boss level there is nothing else to refuel from, so each drone gives back 2% there. (It was 1% everywhere.) In simulated fights, a player who circles and shoots never dropped below 80%, at 2% or at 5%, because the boss builds so many drones. So there fuel only presses a player who hides.
- The warning comes at a quarter of a tank, 30 seconds from empty at top speed.
- These numbers are first guesses. The largest maze takes about 25 seconds to cross in a straight line. Watch out for nagging, above all on level 1, where a new player is still learning.
- Playtested: playing normally it is never an issue, and hiding too long gets you. That is the goal, so it stays. (Done)
- **Tests:** standing still runs a tank dry in the end; drones refuel only on the boss level; a factory always gives back the same amount.

### 8d. Missiles for the player
A few powerful shots to save for the right moment, launched with the right mouse button.
- Five to a tank. A new tank brings five more, so losing one is not all bad. The panel shows how many are left.
- `E` launches one too, for playing without a mouse.
- Decided: they fly straight where the turret points and make a big explosion. The turret already does the aiming, and homing would make assassins and lancers too easy.
- Decided: every new level starts with five again. Otherwise people would hoard them for the boss.
- They are for what shells are poor at: a crowd of drones, a bulwark, or opening up armor. Settle the size of the explosion by playtesting.
- The boss's armor resists them: one takes no bigger a bite than a shell. At full strength a simulated player won every fight, in 36 seconds instead of 111. Now it takes 91, mostly because missiles clear the escort. No missile harms any core.
- **Tests:** a tank has five and no more; they never hurt the player; the count starts afresh with a new tank.

### 9. Touch screens
Comes before the gamepad, because it lets anyone with a phone play from a link. In two PRs:
1. **Playing at all.** (Done) A stick appears under each thumb: the left drives, the right aims and fires while it is down. The menu has buttons for the difficulty and for starting, and a tap leaves an end screen. In a window too small for the panel, everything is drawn smaller, so that a phone shows as much of the maze as a desk does.
2. **Everything else.** (Done)
   - A swipe launches a missile, and the panel has a button for pausing. The pause screen has buttons to resume, for the sound, and to quit. The game pauses by itself when it cannot be seen.
   - **A simpler panel**, on every screen: four lamps for the four quadrants, as in the original, instead of eight. The nearer the nearest factory in a quadrant, the brighter its lamp. The map and the score for the next tank are gone.
   - In a small window, text shrinks less than the maze does. The page keeps clear of the notch, and asks for a phone held upright to be turned.
   - The view does not stop at the edge of the maze for someone playing by touch, or the tank would end up under a thumb.
   - The page can be added to the Home Screen, to run full screen.
   - For testing, tapping the title five times brings out buttons for the level and the eight tanks.

Missiles went through three versions. A button that launched at once was hard to aim, and one that loaded a missile for the right thumb to aim took a tap too many. Now a quick, straight swipe launches one that way. The gun waits a quarter of a second before it fires, until it is clear that the thumb is not swiping.

### 10. Gamepad
- Twin-stick controls: left to drive, right to aim, trigger to fire. They can feed the same commands as the thumbs.

### Saved for later
- The Shade drone described in step 5b.

## Deliberate differences from the original

- The tank survives several hits, and touching a wall is harmless.
- Walls block explosions, so they work as cover.
- The basic drone never fires. The original's fired very rarely.
- Driving is directional: hold a key to go that way. There are no gears.
- Every kind of drone but the drifter is our own invention.
- Clearing a maze moves on to the next level instead of repeating the same one.

## Open questions

Each has a default to use until someone decides otherwise.

- **What happens when fuel runs out?** Default: lose a tank, as in the original. (Built this way.)
- **How dangerous is a factory's explosion?** Default: up close it badly damages a healthy tank but doesn't destroy it. (Built this way; drones caught in it can still finish the tank off.)
