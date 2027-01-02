# The simulated engine

An engine worked out from its dimensions: the gas in its pipes, cylinders, plenum and turbocharger is computed, and the
sound is what leaves the tailpipe and the air inlet, and what the cylinders put through the structure. It is recorded
like a perfectly clean engine on a silent test bed, every speed and pedal held still, and the recordings go through the
same pipeline as any other. The player and the bank's format are as they were.

- `crates/engine-sim`: the simulation. No dependencies.
- `crates/engine-lab`: the window to run it, hear it and turn its numbers. Needs egui and cpal.
- `engines/*.txt`: the engines, a number a line with its unit and what it is.
- `tools/microphones.py`: fits what a recording's channel does to the engine's sound.

## Use

The window, from this folder:

    cargo run --release -p engine-lab

*Run* plays the engine live; the sliders on the left change it while it runs. The ears begin at the exhaust, as the
recordings' microphone had it, or behind the car where there is no such file; the lists at the top move them to the
airbox, ahead of the air inlet, and so on. Live, the gas is computed in coarse steps (some 0.5 s of computing for a
second of sound on a Ryzen 5800H). Those lose most of the turbulence above 2 kHz, so the engine tells how much of its
flow is turbulent at each instant and how quick its eddies are, and the listener makes that noise itself; what the notes
lose is put back by a fixed curve (both from `examples/dull.rs`). What is to be judged closely is better made as a run
in fine steps, further down. *Record the engine and make its bank* does all of what follows here.

Under *Sources* each source's level is set: for the live sound, for runs made from then on, and for banks. *Hear again*
beside a run listens to it once more with the levels and microphones as they are now, in some seconds, for the gas is
computed already. The `[noise]` numbers are the engine's, and a run must be made anew for them.

*Microphones* shows what each makes of the sound. A recording's channel has a curve for each source; a place has where it
stands and one curve for all. Draw over a curve to change it; *Smoother* evens out a ringing. *Save as* writes it to
`data/microphones`, under a new name as a microphone of its own. Much of the noise that stands still while the revs
move has its colour from these curves: on board and at the exhaust they are fitted to recordings, ringing and all.
*Ideal* has none of it: a metre from every source at once, in the open and flat, nothing from a recording. As loud as
the sources truly are there the exhaust drowns the rest: mix them with the sources' levels.

A lap follows a table of time, rpm and throttle. If it also has what was asked of the engine, as a share of the torque it
can give (`demand`, the car model's `powerunit.ice.normalised_demand`), the engine follows that instead: with the
driver's pedal up it may be working hard, or not at all. (With `torque` and `max_torque` alone it follows those.) How far
its throttles must open for a share of the torque is measured on the engine itself first, which takes some seconds. The
lap it starts with is `data/session81_lap8.csv`, lap 8 of `81.dscope`, made by `tools/dscope_lap.js`: the pedal is up for
22 % of it, and for 30 % of that nothing at all is asked of the engine.

From the command line:

    cargo build --release --workspace
    target/release/engine-sim record engines/f1-2030-v8-turbo.txt out/simulated/v8_2030 4 data/microphones/on_board_left.txt+data/microphones/on_board_right.txt data/microphones/exhaust_on_board.txt
    target/release/sound-lab simulated <bank.json> <its engine's list> <its exhaust's list> out/simulated/v8_2030/on_board_left.txt out/simulated/v8_2030/exhaust_on_board.txt <new bank.json>

The 4 is the steps the gas is computed in for a sample of sound. Behind the exhaust and at the airbox, pedal down and
up, the 2026 V6 in 4 steps is within 1.2 dB of itself in 8 in every octave to 11 kHz, and live, in one step, within 2.5
dB but for the one at 1 kHz at the airbox (4 dB). Engines without a turbine come less close live: the 2005 V10 has 9 dB
too much at 2 kHz at full throttle, and off the pedal lacks up to 17 dB at 1 kHz and 10 at 2. In 4 steps it is within
2.5 dB.

The new bank has the simulated engine and exhaust, each as loud at full throttle as the one it replaces; the plank,
transmission, kerbs and wind stay. `engine-sim places <engine>` lists the microphones outside the car: ahead of the air
inlet, at the airbox, behind the exhaust and so on.

## What makes it rough

An engine whose cylinders and cycles are all alike, in air without turbulence, sounds like an organ: right on average in
every harmonic, and dead. This one was that at first. What was added, and where its numbers are:

- **Turbulence** (`[noise]`). The flow through each valve and through the turbine breathes with its eddies, so the noise
  swells and dies with every pulse. This is the fuzz on the notes; in AngeTheGreat's Engine Simulator a random jitter of
  each pulse does the same work. The tailpipe's mouth throws out the eddies the stream carries.
- **No two alike.** The primaries' lengths and the mixtures differ a little (`longer`, `richer`), and each cycle's burning
  from the last (`[uneven]`). The notes between the multiples of three are made of this: with equal pipes they are 20 to
  30 dB too weak.
- **Off the pedal another engine** (`firing`, `late`, `misses` in `[fuel]`): every second cylinder
  fires, a little and 28 degrees late, so it is still burning when the valve opens; some firings fail.
- **Bangs** (`[bangs]`): a charge that did not light may go off in the hot exhaust. On an upshift the sparks are cut, on a
  downshift the engine gives itself a burst of fuel (`blip`); both are known from how fast the revs change. The road
  cars have none.
- **The gears' noise** (`gears` in `[structure]`), which stays when the load goes.

The sizes are guesses within what the literature has, chosen so that the noise, the pulsing and the notes between lie
where the recordings have them.

## Another engine

Copy a file in `engines`, or start from *New engine from a few numbers* (firing angles, banks, bore, stroke and limit;
the rest is set by usual proportions), and change what is known. For 2030, `f1-2030-v8-turbo.txt` is a guess at rules
not yet written: a flat-plane 2.1 l V8 with one turbocharger. What matters most to the sound, in order: the firing
angles and which cylinder is on which bank, how far the primaries' lengths differ, the tailpipe, the boost and the
turbine, the valves' timing, the limiter.

Of a new engine trust the places outside the car. A recording's channel was fitted with the V6, and how much of each
cylinder such a microphone would have of another engine is a guess.

## What speaks for it, and what does not

**The gas.** `crates/engine-sim/tests/pipes.rs` sets the pipes against exact solutions: a shock tube, a loud wave that
steepens, the notes of a pipe open at one end, second order accuracy. The open end's reflection is Levine and
Schwinger's, the pattern of what it throws the exact theory's.

**The engine.** A second model of the same V6, written apart from this one for the purpose, came within 2 % on power
(353 against 357 kW at 11 500 rpm), exhaust temperature, pressure before the turbine and turbocharger speed. That was
with the numbers the V6 had until January 2027, 1.55 bar of boost among them; the second model has not been run with
those it has now. The 2006
V8 makes 564 kW at 17 500 rpm, where the real ones made 540 to 560.

**The boost.** The real engines are said to run 3.5 to 4 bar at some 120 000 rpm. The rules of 2026 allow 4.8 bar in all
(3.8 over the air's), 150 000 rpm and a compressor of 100 to 110 mm. At 10 500 rpm and full throttle the V6 has 3.6 bar
over the air's, 120 000 rpm and 394 kW; the car model has 414 there. With the fuel the rules let in, a cylinder filled at that
boost would hold twice the air it can use, so the inlet valves must shut early: 47 degrees before the piston is down.
That is worked out, not published. What still differs from the car model: about a tenth less torque along lap 8 at full
demand; 9 % more air at 10 500 rpm and up to 40 % more at 7000; at 6500 rpm and under, settled, hardly any boost and 60 % of the torque; and
after a slow corner 2 to 4 s until the boost is back, which the car model does not have at all.

**The recordings on board say nothing of whether the engine is right.** With each channel's response fitted, the
simulated V6 is 2.5 dB (left) and 2.6 dB (right) from the harmonics at speeds held out of the fit. But so is one equal
pulse a cycle with no engine behind it, to the tenth of a dB. Those microphones have in effect one cylinder, through a
response with notches 20 dB deep: they fix what a channel makes of the engine, not the engine. None of fifteen
dimensions, moved two standard deviations either way, changed the held-out error by more than some 0.1 dB. The
dimensions in the V6's file are therefore from the rules and the literature, not from the recordings.

Two recordings from Monza were kept out of everything. The simulated V6 through the same channels is 5.9 and 7.2 dB from
them, the real recordings the channels were fitted to 5.4 and 6.8 dB: a channel holds for its own recordings, and another
car or track is as far off as that whatever makes the sound.

**The exhaust's channel says a little.** There the simulated engine does better than a pulse a cycle (5.2 against 7.2 dB,
held out), for it has the multiples of three that a bank of three evenly firing cylinders makes.

**Off the pedal** the recordings keep the harmonics they have on it, 2 dB apart on board at the same speed, and the
exhaust's multiples of three lead the others by 15 dB: a whole bank goes on firing evenly. Three of the V6's six
cylinders do so here, on 12 to 16 kg/h, for some 20 kW: within what the rules allow at that power (C5.2.5). How loud
that is the recordings cannot say, for the broadcast evens out their loudness. The simulated banks are therefore quieter
off the pedal than those made from recordings, by what the simulation has for it: 10 to 11 dB on board, 8 to 9 at the
exhaust.

How much the engine works then is the lap's to say, not the engine's: nothing in its file keeps it under load. In
five sessions of December 2026 (`powerunit.ice.normalised_demand`, pedal up) the median was some 0.8 under 7000 rpm, 0.5
at 8500 to 10 000, 0.2 at 10 000 to 11 500 and nought above, and anything from nought to one at any speed. A bank is
therefore recorded at no load, half of the torque the engine can give and all of it, and the player picks by the demand,
not by the driver's pedal. Three cylinders fire alone only under about a fifth of the torque. The recordings have that
sound at every speed with the pedal up, and what was asked of those engines is not known. The one load an engine still
gives itself is a downshift's `blip`, for a cycle or two.

**As a listener would hear it.** Averages hide what makes an engine sound alive, so 99 measures were taken of each
state of a lap (on the pedal, off it, at the lift and at shifts): noise between the notes and its pulsing, likeness of
one cycle to the next, roughness, bangs, spectrum. In halves of the spread the real recordings have among themselves,
with 1 the edge of it, the mean distance is:

| | full | lift | off the pedal | downshift | upshift | all |
|---|---|---|---|---|---|---|
| a real recording on board, against the others | 0.51 | 0.67 | 0.57 | 0.54 | 0.51 | 0.54 |
| a real recording at the exhaust, against the other | | 1.31 | 0.80 | 0.71 | 0.66 | 0.83 |
| on board, left | 0.64 | 1.20 | 0.78 | 1.76 | 0.78 | 1.02 |
| on board, right | 0.71 | 1.15 | 0.79 | 1.82 | 0.98 | 1.08 |
| exhaust on board | 0.77 | | 0.75 | 1.19 | 0.91 | 0.90 |
| its bank, engine | 0.64 | 1.38 | 1.44 | 1.52 | 0.66 | 1.06 |
| its bank, exhaust | 0.70 | 1.61 | 1.34 | 1.66 | 0.84 | 1.14 |
| behind the exhaust | 2.27 | | 2.00 | 2.23 | 1.98 | 2.12 |

The real ones on board are the middle of twelve recordings, each left out of the spread in its turn; the worst is at
0.84. At the exhaust there are two, and only one of them has full throttle, so that spread is poorly known.

These were measured before the channels were fitted again on 2 January 2027. Until then all three had a hole 12 to 15 dB
deep at 3.4 kHz and nothing over 12 kHz, both the fitting's own mistakes. From 2 to 11 kHz they now lie within 3 dB of
the recordings. The same lap in 4 steps goes from 1.04 to 1.07 on board left, 1.07 to 1.11 right, and 0.95 to 1.02 at the
exhaust: no nearer by these measures. Banks made before then have the hole.

The table is also from before the engines lost their load with the pedal up and their noise was turned down. On the first
45 s of lap 8 of `81.dscope`, which has both and much of its braking with nothing asked of the engine, the same measure
gives the run straight from the engine 1.90 on board left and 1.90 at the exhaust, and its bank 1.75 and 1.97: further
from the recordings than the table says, mostly because those, evened out by the broadcast, are as loud off the pedal as
on it. Bank and run agree: within 1 dB on board at every steady load but 60 to 90 % (3 dB louder, where the run waits for
its boost), 1 to 3 dB quieter at the exhaust under a third of the load, and peaks at downshifts of 1.33 and 1.34 of full
throttle's mean on board, 1.16 and 1.62 at the exhaust.

On a downshift it is mostly the bangs, sharper than in the recordings; at the lift, the loudness the broadcast evens out.
Behind the exhaust, where nothing was fitted, the engine is further off than through a recording's channel: sharper, with
less rumble under 250 Hz. Some of that is the microphone's own, wind and the broadcast's limiter; how much is not known.

**The places outside the car** rest on acoustics alone. Nothing recorded there was used or compared.

## Not known, or not done

- The film of the Alpine being started (`alpine_start_hp.wav`) has, at part throttle from 3900 to 5400 rpm, multiples of
  two and four of the cycle in front. This V6 firing evenly cannot make those: the revs inferred for that film are wrong,
  or cylinders were cut. It was left out of the fit.
- The turbocharger's tones are as loud as an estimate has them, for seven full blades, a number not known either. At
  120 000 rpm their lowest is at 14 kHz. At full throttle they are 6 dB quieter ahead of the car than the exhaust is there (96
  against 102 dB): turn them with `[whine]` in the
  engine's file or with the source's gain in the window.
- A metre from the tailpipe the V6 makes some 123 dB at full throttle (4 dB less than with 1.55 bar: the turbine takes more out of the gas); what was found in the literature is 128 to 134.
  The banks are not touched by this, for they are made as loud as the ones they replace.
- The pipes are one-dimensional: no cross modes in the plenum or the tailpipe, which begin near 3 kHz.
- Live, a V10 or V8 without a turbine is brighter at full throttle and duller off it than in a run (see above).
- The levels, likenesses and differences from the recordings given above for banks and runs of the V6 are from before its boost was
  put right. Since then only these were checked again: the fit to the recordings (2.5 dB on board left, 5.2 at the exhaust, both as
  before), and lap 8, on board within 1 dB of what it was at each load, at the exhaust up to 2.3 dB quieter at part load.
- No knock, no valve bounce, no gear whine; the last is the gearbox layer's.
- A bank holds the engine as it is at steady speeds and loads, and besides that (simulated engines only; optional parts
  of the file) how the noise swells with each pulse, single bangs in three cases (hardly any load, a downshift, an
  upshift), and how a lift dies away while the turbocharger still turns. What else the engine remembers, such as boost
  that is late when the load comes back, only a run straight from it has (*Make a run*).
- The microphone files are made from recordings, so they stay in `data`, which is not published. Without them the window
  and the program have the places alone.

To fit the channels again, or those of other recordings:

    python tools/microphones.py engines/f1-2026-v6-turbo.txt data/microphones on_board_left=data/reference/onboard_0.csv@20 on_board_right=data/reference/onboard_1.csv@20 exhaust_on_board=data/reference/exhaust.csv@7
