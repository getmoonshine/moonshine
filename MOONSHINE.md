# Moonshine 4.99

A personal fork of [VODKA](https://github.com/skuza-oss/vodka) 0.9.0, which grew out of larp / LarpCity.
Free software under the GPL-3.0-or-later, like the projects it is built on. `LICENSE`, `third-party` and every
upstream notice are kept. Changed December 2026: launcher, overlay, F10 menu, notices, and the engine rules below.

The public version is what `MAKE INSTALLER.bat` builds (`MOONSHINE_PUBLIC=1`, `launcher/src-tauri/src/edition.rs`): its version is in `MOONSHINE_PUBLIC_VERSION`,
it has a settings folder of its own (`app.moonshine.public`), no Engine page, and holds every console to 30. Since 1.0.3 its consoles start with VSync on, and those made before got it once (`migrate_console_vsync`). Its Update button (`self_update.rs`) reads the address in
`MOONSHINE_UPDATE_URL`: the newest release on github.com/getmoonshine/moonshine. `MAKE INSTALLER.bat` writes the `moonshine-update.json` that belongs there.

Font: Host Grotesk, SIL Open Font License (`launcher/src/fonts/OFL-*.txt`).

## Radeon cards (new in 4.80; none of it was tested on a Radeon card by us)

Both are from Jaxe 2026.12.24.2 (GPL-3.0-or-later, github.com/JaxeMaster/Jaxe), after reports and work of ZonX, clancy-larp and their players.

- **Ray guard** (RX 9000, on by itself; `LARP_RAY_GUARD=0` without, `=1` on any Radeon). Some of these cards stop at the program that sorts the reflections' rays. They use a
  second build of `6d7fe7745ab9c6d8` (`shader-replace/radeon-rays`), in which a ray from or to nowhere, or without a direction, is a miss. Other cards use the plain one, byte for byte.
- **Radeon safe mode** (off; Settings, Game, Fixes; `LARP_RADEON_SAFE=1`). Leaves out four draws that Radeon cards were seen to stop at or to draw wrongly
  (`vendor.rs`, `RADEON_LEFT_OUT`). The dots of weapon sights go missing with it, so it is for those whose game crashes.

## New in 5.0

Not seen in the game when this was written.

- **No stripes under lamps** (`evennoise.rs`, `LARP_EVEN_NOISE=0` without; every card, with ray-traced local shadows or not). For small shadows the game walks from each pixel across the picture towards each lamp, and hides the steps with a noise.
  Four of its programs do every second pixel only, and on a checkerboard that noise makes waves of 5 pixels: slanted stripes on cars at night. Measured in a picture and reckoned, they agree in direction and width. The four get other numbers in the same
  formula, so the work is the same. In a model of the game's smoothing and its upscaler 0.0045 is left, where 0.0111 was. It is the game's own fault, not one of the translation.
- **A card that stays far too full lets go of more** (`breath.rs`). The title's streaming budgets stopped at 60 % and a run at 4K stayed 200 to 590 MB over. While it is more than 150 MB over they now go on down to 40 %, a step in 60 frames, and come back as before.
  The log says every 600 frames what each of the ten holds.

## New in 4.99

Not seen in the game when this was written.

- **Ray-traced shadows of lamps hold still** (`shaders/replace/steady.hlsli`, `LARP_STEADY_LAMPS=0` without; every card), after a player saw them boil at night. The game evens such a shadow out over three frames at most, so its soft edge is a third
  chance in every frame. Now eight, from the third frame on. Reckoned beside the game's way with rays that hit by chance: 40 to 65 % less change from frame to frame in the middle of an edge, the light the same to within a hundredth. A pixel that
  goes from full light to full shadow starts over, so what moves is halfway there in two frames as before; the last bit of it fades for longer. It costs nothing to speak of. Only with Ray-traced local shadows above Low.
- **Four switches of the Engine page work** (`config.rs`). Let go when VRAM is overfull, Keep the card awake, Hold the draw distance and Quicker shaders were on, as they should be, but the launcher did not know their names, so turning them off did
  nothing (4.95 to 4.98). A test now holds every switch of the page against the launcher's list.

## New in 4.98

Not seen in the game when this was written.

- **Quicker shaders** (`shader_replace.rs`, `QUICK`; `LARP_QUICK_SHADERS=0` without; NVIDIA alone). Seven of the game's compute programs in the hand-written form of Tequila 0.7.0 (GPL-3.0-or-later, recompdev and contributors).
  Tequila has 64 that we had not. 46 of them fit this engine as they are. Those were reckoned on the processor beside the game's own, with wild and with likely inputs. Eleven gave the same values, one of them to the rounding, and seven of
  the eleven took time in our runs: 1.4 ms of a frame at 4K, all told, before. The rest are left out: they give some values that differ (the fog and clouds, the resolve of the game's own upscaler, the bent cones), or could not be judged.
  Tequila says itself that its rewrites hardly move the frame rate.

## New in 4.97

- **Crisp reflections and Raw reflections can always be turned off** (`render.ts`). Both need Ray Reconstruction. With that off their switches were greyed out, and one that was on stood on for good. It did nothing then, but looked stuck. Found by a player.
  With Ray Reconstruction on, each flip of Crisp reflections reaches the picture at once, in the launcher's file and with F10 (now a test).

## New in 4.96

Three things from Tequila 0.7.0 (GPL-3.0-or-later, recompdev and contributors; the first of them from larp-more-better v0.8.1). None was seen in the game when this was written.

- **Draw distance holds for objects** (`larp-hle`, `hold_object_distance`; `LARP_HOLD_DISTANCE=0` without). The game copies the setting into the number it divides its distances by as it applies its settings (title+0x2243612), and puts 1 there
  as a world begins (title+0x1df504d). So what was set before the start moved the grass alone, until something was changed with F10. Now it is put back once a frame, and the log says when. The PC presets Low (70 %) and Medium (90 %) get it too.
- **Texture uploads are spread over frames** (`mips.rs`, `pace`; `LARP_MIPS_FRAME_BUDGET_MB`, 48; `0` without). A burst of streamed textures went ahead of one frame, all of it. Past 48 MB a frame the rest waits, at most three frames or so, but never one
  that something may be reading already: a thing keeps its last texture, whole, until the new one is there. The log has the largest burst (`texture uploads:`). In the run of 25 December one such copy took 90 ms; how large it was, that log did not say.
- **The card stays awake** in menus and on black screens (`cardawake.rs`, `LARP_CARD_AWAKE=0` without; NVIDIA alone), for three minutes at most: the driver's boost, and a little work on a black screen. Tequila measured four or five frames of 40 to 57 ms
  after each menu on an RTX 4080 SUPER, and one or none with it.

## New in 4.95

Neither was seen in the game when this was written.

- **Vignette goes off** (`vignette`, `LARP_VIGNETTE`; `screen_effects.rs`, `7c649c422f6208e4.pixel.hlsl`), after a player found that the switch did nothing. The game's last pass darkens the corners twice: before its tone curve, and after. To 1.0.7
  only the second was left out. Now both are, and the switch shows at once, without a new start. The darkening while aiming or driving fast comes by the first of them, so it goes with it.
- **Let go when VRAM is overfull** (`breath.rs`, `LARP_BREATHING_BUDGETS`, on; `=0` without). The game streams by ten budgets, set once at its start, and asks for them anew at each look (title+0x5097550). In a run at 4K with the game's own upscaler on an
  8 GB card, the card held up to 7.3 GB of the 6.9 Windows gives it: 22 frames a second became 15, and 587 of the 690 long frames of the run were in those minutes, with the textures at their last level all the while. Now, while the card
  is over what Windows gives, the budgets go down in small steps to 60 % at the least, and the game lets go of what matters least to it. They come back once there is room and the textures have their detail. A card with room never gets here.

## New in 4.94

- **Trees have leaves in ray-traced sun shadows** (on with Ray-traced sun shadows, for Custom; `shaders/replace/leafy.hlsli`, `shader-replace/leafy`, `LARP_LEAFY_SHADOWS=0` without). The aim test of 4.93 was pointed at a round tree, palms, trunks, poles, a car and houses.
  The leaves, and only they, have a material of type 3 whose picture is cut off at 0.1; low shrubs too. The game's shadow programs let every piece of type 3 stop the sun, so the simple shape rays have of a tree threw one solid blot. Now such a
  piece stops the sun only where there is a leaf, and the ray goes on through the gap otherwise. The leaves are made up, at most 40 by 19 cm, thicker and thinner by the twig, and stay with the tree. They are not the ones one sees on it.
  Only the rays near the camera have it, not those for what is far away. The plain builds of the ten programs are byte for byte what they were. Tried on a stand-in tree, not seen in the game when this was written.

## New in 4.93

- **Aim test** in place of the Tree finder (Engine; not in the public version; `LARP_TREE_FIND=1`, `treefind.rs`, `shaders/replace/aim.hlsli`). The Tree finder said that all that stands still is of one kind for rays: trees, poles and signs. But each piece of each thing has a
  record of its material, which the game's shadow programs read. So the ten that trace shadows near the camera have a second build, used only with this test, which writes down the record of what throws the shadow in the middle of the screen. The log
  has it, and which of the sun's shadow programs run. The plain builds of the ten are byte for byte what they were.

## New in 4.92

- **Free it now** (Home and Performance, `gpumem.rs`). When Windows' desktop, dwm.exe, holds 1.1 GB of VRAM or more, one had to sign out of Windows. The button starts the desktop anew after a word about it and one Windows prompt, and says how much came
  free. Not while the game runs, and once in two minutes at most. After a player freed 2 GB with a script that did this and also turned the graphics card off and on. The card is left alone here: one that does not come back on stays off after a restart.

## New in 4.91

Both are from Darner v2026.12.25.01 (GPL-3.0-or-later), done here in `apps/larp/src/finer.rs`. Neither was seen in the game when this was written.

- **Sharper textures** (off; Settings, Graphics, Detail, and F10, for Custom; `sharper_textures`, `LARP_SHARPER_TEXTURES`; changes while the game runs). Under an upscaler the engine loads textures for the smaller picture it draws, and from 100 km/h on
  it holds back all that would get finer. With this they are loaded for the size of the screen, up to one level finer, at any speed. It takes video memory.
- **Light in the whole picture with Global illumination on Ultra** (`LARP_LIGHT_PROBES=0` without). A ray names its light probe with 16 bits, and past about 1440p inside there are more probes than that: the lower part of the picture had
  no light but that of lamps. There the probes are 16 pixels apart in place of 8. Up to 2560x1440 inside nothing changes.

## New in 4.90

- **Crisp reflections** (off; Settings, Graphics, Image quality, and F10, for Custom with DLSS and Ray Reconstruction; `crisp_reflections`, `LARP_CRISP_REFLECTIONS`). Ray Reconstruction blurs what a surface reflects by the roughness it is told.
  With this it is told less than there is for what is shiny (half for as good as a mirror, all of it from 0.6 on), and keeps more, some grain too. Only its own guide changes. Asked for by a player. Not seen in the game when this was written.
- **Raw reflections say when they cannot be** (`render.ts`). Past 65,535 x 64 pixels inside (4K at Ultra quality or Native) the engine leaves them off. The launcher let one turn them on all the same.
- **Tree finder**, a test (Engine; not in the public version; `treefind.rs`, `LARP_TREE_FIND=1`). Ray-traced sun shadows of palms look like cut from paper, on Medium and High. The game's shadow programs for rays test no leaf, and the trees seem to be simple
  solid shapes in its ray-tracing data. Its shadow maps have the leaves, and the game draws both ways side by side, tile by tile. To leave trees to the maps they must be told from the rest: this hides what rays can hit by its kind, one of eight at a time.

## New in 4.89

- **The shadow under moving cars and people keeps still** (`shaders/replace/34fb51b8a0312e82`, `grain.rs`; "Smooth moving shadows", `LARP_CALM_SHADOWS=0` without). 4.87 took about half of its flicker, and only with DLSS, FSR or XeSS and
  without Ray Reconstruction. A player still saw it, with the game's own upscaler too, under cars that move and none that stand. It is in the game: near what moves it keeps one frame of light, as a shadow would trail otherwise.
  - A shadow goes with what throws it. So up to five frames before are now taken from where the shadow was then. The game's motion vectors say how a point of the car went on the screen; taken that it went along the road, that gives its
    way in the world, and the shadow's is the same. They count where the same surface was there, and stay as near to this frame's light as the pixels around are to each other. The road's soft reflections get the same.
  - Measured on two scenes of our own, a car that crosses the view and one that comes at it, against 800 to 1,500 rays a pixel: what changes at random from one frame to the next is 79% less than the game's (4.87: 56%), blotches are half.
    The shadow is a little softer than in 4.87. Switched off, every number is the game's own. The camera stood still in both. It was not seen in the game when this was written.
  - It works with every upscaler and with Ray Reconstruction now. Only the pixels near what moves cost anything.

## New in 4.88

- **PS5 Pro and PC Ultra have the shadows of Series X** (`consoles.ts`, `graphics-presets.ts`). A player saw shadows boil and flicker under cars with PS5 Pro, and none of it with Series X in the same build. PS5 Pro differed in two
  ways that touch shadows: DLSS or FSR in place of the console's PSSR, which keep the grain of soft shadows as detail, and the Pro's ray-traced sun and lamp shadows, with the low shadow maps that go with them. Which of the two it
  was is not known, so PS5 Pro has neither now: the game's own upscaler, and the default shadows. Its better bounced light and finer ray-tracing structures stay. PC Ultra keeps DLSS or FSR and loses the ray-traced shadows.
  Profiles made before get this as the launcher starts. Custom has the ray-traced shadows for who wants them.
- **The boot screen tells how far it is** (`pipeline/make.rs`). The game creates its shaders in bursts. With the first burst made before the next was known the bar went to 100% and never came back, while thousands were still to do. Now it
  goes back when much more turns up, is full only when nothing is left, and says how many are. It says that the first starts, not only the first, can take long.
- **The last few shaders no longer hold the boot screen up** (`LastFew`). One that never ends, or a few new ones now and then, did for ever. After 45 seconds with 64 or fewer left the game goes on.
- **A stick that is let go is let go** (`gameinput.rs`, `sdl.rs`). The threads that read the pads run ahead of those that build shaders and draw, and when the one that reads Xbox pads has been stuck for 0.4 seconds nothing counts as
  held. This follows a report of a car that kept turning during stalls. It was not reproduced here.

## New in 4.87

- **No more grain in the shadow under moving cars and people** (`larp-gpu`, `grain.rs`; `shaders/replace/34fb51b8a0312e82`; "Smooth moving shadows", `calm_shadows`, `LARP_CALM_SHADOWS=0` without). It was seen under an ambulance at
  dusk, in 4.86 with Clear picture. It is older: a clip of 12 December, with plain Vodka, has it under every car that drives, and none under those that stand.
  - Where it comes from: the game makes the soft shadow right under things from eight depth samples for every second pixel, other ones each frame (`CS_ScreenSpaceBentConesCheckerboard`), and leaves it to the pass behind it to make it
    smooth, which takes the mean of up to sixteen frames (`CS_ScreenProbes_TemporalResolve_ReflectiveCaustics`). Where that shadow changes, and in a wide zone around, it keeps one frame, so that a shadow does not trail behind its car.
    A console's upscaler blurs what is left. DLSS, FSR and XeSS take it for detail.
  - What is done: there the light is taken from twelve pixels around too, of the same surface, in place of the frames that are missing. Not their plain mean, which wiped out what a normal map draws: a plane through light over
    tilt, so what follows the tilt of the surface stays, and what does not goes. What has eight frames or more is as before.
  - On a scene of our own (a box on wheels that drives past, one that stands; the game's pass against ours on Direct3D 12 on a processor): off by 0.048 from a smooth shadow before, 0.030 now, of which the reference's own grain is a good
    part; the still road 0.0033 and 0.0034. With the switch off nothing differs by more than 0.00002.
  - Not with the game's own upscaler (the presets of Series X and PS5), which blurs it itself, and not while Ray Reconstruction cleans.
  - Nobody has seen it in the game yet, and what it costs the card is not measured. It shows at once, so F10 can tell.
- **A pixel that is not a number no longer spreads** in the same pass: put in by hand, 40 of them were 713 after nine frames, through the history. Now they are gone in the frame they come in.

## New in 4.86

All of it is off unless asked, or a picture fault less. No preset turns any of it on: presets keep the game's own look. None of it was seen in the game yet.

- **Why Darner looks clearer.** Not by its shaders for the light, and not by DLSS 5, which it has off. It starts the game with six of the game's own screen filters left out (`apps/darner/src/picture.rs`,
  `EFFECTS`): the dark top, bottom and sides, a texture over the whole picture, the vignette, the one for aiming and speed, lens flares, and depth of field. The game's last pass draws the same picture in both forks: on 400
  scenes of random textures and numbers (Direct3D 12 on a processor, against the game's own program) neither differs from it by day. (By night ours presses white lamps down, on purpose.)
- **Clear picture** (Settings, Graphics, Effects, in Custom alone): one switch over those six (`pictureFilters`), each with a switch of its own below. The shadows and lights of the game stay as they are.
  A PC preset made while it is on starts with the game's own look all the same (`pcStart`), and in every preset the two new switches below are held at the game's.
- **Dark screen edges can be left out without square blocks, and at once** (`larp-gpu`, `screen_effects.rs`; `dark_edges`, `LARP_DARK_EDGES`). To 4.85 they were taken out of the game's own programs, of the last pass and of the
  grid of local exposures it reads. Our version of the pass was not used then, blocks could show in the sky, and some shaders had to be made again. Now the pass does it by itself, from a word the game's program does not have. The
  grid stays as it is, is looked up by the colour it was made of (Darner's finding), and what the edges did to it goes out again. Against the game's own program on a scene that never had edges, ours
  is off by 0.000002 on average. Darner leaves them in what it finds. With edges as strong as it reads them in the data of the night (the top at a tenth), the top
  of the picture is 0.28, 0.41 on a scene that never had any, 0.41 in ours and 0.47 in Darner's.
- **Screen overlay** and **Lens flare** (`screen_overlay`, `LARP_SCREEN_OVERLAY`; `lens_flare`, `LARP_LENS_FLARE`), new, both at once. The flares go by a modifier of the game's own, `PhotoMode_LensFlaresMin`, put on each frame at one call
  (`apps/larp`, `lens_flare.rs`; title+0x494dcb). Both from Darner v2026.12.24.04 (GPL-3.0-or-later). The game's other versions of its last pass (with film grain, two gradings at once, or motion blur kept apart) keep the edges and the
  overlay, as in Darner; none was drawn with in a drive of 3,255 frames.
- **Four picture faults less**, all of them Darner's finds or fixes in the same programs (`shaders/replace`, GPL-3.0-or-later):
  - Square blocks in the shadows of lamps (`4e816e1ef600ddcf`). The console looks at a tile's 64 pixels at once, a PC's card at 32, and each half judged the tile by itself. The halves are joined now.
  - Black squares on the ground at some sizes, those whose width is not a multiple of 128: 3440x1440, or 2560x1440 with DLSS Quality (`e4a9f58e3acfcf7b`).
  - Single pixels that are not a number, which grow into blocks over the next frames (`2dc364df5d3278b8`, `940c2635dc1312f4`, `f0c91b4d2578f5bf`). The console's multiply gives 0 for 0 times anything.
  - Blocks in pools and shallow water (`water_transmission.hlsli`): by GCSC666 for Darner, after GIMZZY's in funk-larp 1.5.2.
- **No stains from raw reflections** (`34fb51b8a0312e82`; `rr/raw.rs`, `mixes_history`). Where a surface stops having rays of its own, the game mixes in what was there the frame before. With raw reflections that is a single
  bright ray, which then stays. While they are raw only what the game's probes left is mixed in. Darner does it always. With the game's own reflections it stays as on a console.
- **DLSS 5, for those who turn it on in Custom, starts as in Darner**: local tone 100% (0% before, which left out most of what it does to the light) and the automatic mask off.
- **A card that can't run the game is told so first** (`launcher/src/unsupported-card.ts`): on the setup page, above its steps, before half an hour of shaders. It goes by the card's name: GTX, GT and MX, Radeon RX 5000 and older,
  Intel's UHD and Iris. The game's lighting needs ray tracing of tier 1.1, and nothing is stopped by the message.
- The other shaders both forks rewrote were compared one by one (96 files; 35 now do the same line for line). Of the rest ours also work on very wide pictures (9 bits for a tile's place) and refuse rays that begin behind their
  start, and almost everywhere they take as many instructions or fewer: nothing there would make Moonshine faster.

## New in 4.85

- **Raw reflections are as bright as the game makes them** (`larp-gpu`, `rr/energy.rs`). The game lets bright rays weigh less when it takes the mean of its reflections. In their raw form it does not take that mean,
  NVIDIA's model does, and a plain one: about twice as bright on a floor that mirrors something bright, with sparks. A pass right behind the game's now scales each pixel's own ray by the weight the game would give
  it. On textures of our own, with one ray in eight at 100 and the rest at 0.1, the plain mean is 12.6, the game's 0.255, and the pass comes within an eighth of the game's. From Darner v2026.12.24.04
  (GPL-3.0-or-later). There the words of the rays say which pixels have one; here the sign of the resolve's own distances does. Nobody has seen it in the game yet. The log says `raw reflections: as bright as the
  title makes them`, or why not, and what the game's blur behind it reads.
- **A list of the game's that grows too long no longer writes over other memory** (`apps/larp/src/record_guard.rs`; `LARP_RECORD_GUARD=0` without). The game works out the size of some of its lists in 32 bits and
  keeps 16 of them (title+0x4DA2EB0). Past 65,504 bytes such a list believes it is a few bytes long, and what comes next lands 64 KB below it: a crash later, somewhere else. Now the oldest half of the list goes
  before that. From Darner, which found it (GPL-3.0-or-later). The log says when it had to.
- **The shader folder is no longer called damaged when it is not** (`pcsetup.rs`, `SHADER_PACK_SHA256`). System and every log said "One or more files differ from the bundled shader pack" from 4.29 on, in every
  public version too: the number the folder is compared with was not counted again when shaders of ours joined the list. A test goes by the list now.
- **A long session writes a smaller log** (`stages.rs`, `said`): after a quarter of an hour the five lines that came every second come every tenth. A game left open for a night (8 h 40 min) wrote 70 MB.

## New in 4.84

- **Presets share what is ready.** The list of shaders known to be on the disk (`pipeline/manifest.rs`) had an identity that counted the preset's name, its resolution and ten other things no
  shader knows of. So every preset had a list of its own, and the first start with it went through 85,000 pipelines again: 56 to 63 s until all were ready, against 11 s with the list
  (logs of 24 and 25 December, RTX 5060, Ryzen 9 5900X). They all use one list now. The first start after an update still takes the long way once.
- **Black squares in sun shadows** (`larp-shader`, `emit/bitcode/loops/stops.rs`; `LARP_LOOP_STOPS=0` without). A lane stopped in a loop left the program, and NVIDIA's driver could then leave
  lanes out behind the loop. It leaves the loop now. From Anachronic 1.0.1-rc.1 (GPL-3.0-or-later), which saw it on an RTX 4090 with driver 621.47. We never saw it ourselves.
- **A rare stop a few seconds after the start** (`apps/larp/src/loading_frame.rs`; `LARP_LOADING_GUARD=0` without). From Anachronic too, which counted it in 2 of 243 starts.
- **"Prepare shaders" prepares the shaders the game asks for.** Since 4.36 the launcher asked for lean drawing stages (`LARP_LEAN_DRAWS=1`) only when it started the game. So the button made 25,752 shaders
  under other names, in four and a half minutes, and the game made its own again. Our mistake, and in every public version up to 1.0.4. The engine has them on by itself now, and the launcher hands its rules
  to both (`ENGINE_RULES`, `process/environment.rs`).
- **Raw reflections** (off; Settings, Graphics, Image quality, and F10, for Custom with DLSS and Ray Reconstruction; `raw_reflections`, `LARP_RAW_REFLECTIONS`). The game traces a reflection for some of the
  pixels, fills the rest from around them, mixes in earlier frames and blurs. NVIDIA's model then cleans what is smooth already. With the option every pixel has a ray of its own and the model gets it as it was
  traced (`apps/larp`, `gi_ultra.rs`; `larp-gpu`, `rr/raw.rs`; eight programs, `by_hash/raw_reflections.rs`). While Ray Reconstruction does not take the frames the game cleans them itself, at that size.
  Glass is left to the game. The way is Fidelity's, by 808squigg, by way of Anachronic 1.0.1-rc.1 (LITH); the places in the game are from Foxhound's Beer and sov87's larp-rt-ultra (all GPL-3.0-or-later).
  Vodka 0.9.1 has an option of this name that works another way.
- **Ray Reconstruction knows how far away a reflection is** (`rr/hit.rs`; `LARP_RR_HIT=0` without). It wants that to follow reflections as the camera moves. It got the distance of the mirror from the eye instead,
  as in Vodka up to 0.9.0: another texture of the same program. Now it gets the ray's length, kept right behind the program that uses it last, and the same for water, which had none.
- **Bright surfaces keep their earlier frames under Ray Reconstruction** (`rr/convert.rs`). Everything bright was marked as something to trust the present frame for, so sunlit walls and car paint stayed noisy.
  Only a pixel far brighter than those around it is marked now (larp-more-better's rule, by way of Vodka 0.9.1). With raw reflections nothing is marked, as the mark would keep their noise, and the model gets
  the picture without values that are no light (not a number, infinite): one of those stays in its history and spreads (after Vodka 0.9.1).
- **Two story missions no longer end the game** (`larp-loader`, `script_guard.rs`; `LARP_SCRIPT_GUARD=0` without): one as its console game starts, one as something is looked for. From Vodka 0.9.2, after the
  LinkoArts fork and clancy-larp by ka1qux. Whether the first can be finished then is not known.
- **The desktop shortcut is called Moonshine** (Settings, Launcher; `launcher/src-tauri/src/shortcut.rs`). The launcher said it made one of that name, but it was called VODKA, and where Vodka's own launcher had
  one already it made none. One of ours under the old name goes when the new one is made; Vodka's stays.
- **The engine's and the launcher's own tests run here now**, under Wine, with Microsoft's shader compiler and Direct3D 12 on a processor (vkd3d-proton, Mesa's llvmpipe): some 5,000 of them. They found the
  shortcut, and that four files of the shader translator were missing from the list the shader cache goes by (`larp_shader::sources`): a change in one of them alone would have reached nobody's stored shaders.
- **Calm loading screens** (`boost.rs`, `rest_until`; `LARP_CALM_LOADING=0` without). Where no rate was set they ran at 700 to 1,000 frames a second. They run at 60 now. The map, menus and the world are not touched.
- **Home says how the last run went** with the preset in use, and offers a lighter one where the card had too little memory for it (`lastRun` in `sessions.ts`).

## Presets

PC Low, Medium, High and Ultra (`pcEdit` in `launcher/src/consoles.ts`, new in 4.67) are for cards of 6, 8, 12 and 16 GB: upscaling, frames generated 2x
(not under 7 GB), detail and crowds, at a size that fits the screen. Which fits which card is by the launcher's VRAM estimate. Custom is the player's own profile.

Series S, Series X, PS5 and PS5 Pro (`launcher/src/consoles.ts`) set the whole picture and lock it, in the launcher and in F10 (`LARP_PLAY_AS`).
The pixels rendered inside and put out are the same on every PC. The card picks DLSS or FSR where the console has no upscaler of the game's own. They are matched to
what is publicly known about each console, not measured against one. PC is the player's own profile, at any even size from 640x360 to 7680x4320.

## In the game

- **Boot screen:** the system's letter, "Booting Series S", a line about what it is up to (`larp-overlay/src/busy.rs`) and one bar, only while the game itself waits (`LARP_HIDE_PIPELINE_BANNER=1` hides it).
- **F9:** frame rate and 1% low. Top middle at first; the place can be changed. The same switch is in F10 under Display, Overlays (`panel_show`, new in 4.84). Either way it stays as it was left.
- **F10:** a preset has controls, key bindings, brightness and the counter. PC has every setting. Both can exit the game.
- **Trees:** every distance of a frame (where models are left out, where stand-ins and flat trees take over, how fine a model is) comes from the
  game's Object distance. "Tree and vehicle distance" multiplies that one number while they are worked out, so they all go out together; small models
  keep the detail they had. Past 1x every tree has a flat stand-in (on the lowest tree quality small ones have none). Presets use the console's own, 1x.

## Engine rules

4.54 took the tests that are done with off the Engine page. The engine still reads their variables, for tests by hand. Tried and taken out whole: letting go of
unused shaders (4.52: two in three were needed again, and making them again hitched) and sending finished lists early (4.53: the card stood dry as long).

All on, unless said otherwise. Each has a switch on the launcher's Engine page (the ones that are settled are on its Permanent tab), or set the variable to `0`.

| Variable | What it does |
| --- | --- |
| `LARP_STEADY` | The VRAM margin stops rising once raising it frees nothing, and textures are only packed together near the target |
| `LARP_SHELF` | Cards under 13 GB, once VRAM is 95% full: streamed geometry no draw has named for a while is backed by RAM at the same card address. At most 256 MB, 512 on 8 GB cards with 24 GB of RAM or more, 384 on cards under 7 GB, half with less than 16 GB of RAM. On a full card a chunk that is drawn again trades places with an idle one; `LARP_SHELF_MB` sets it |
| `LARP_TIDY` | With `LARP_SHELF`, on cards with a tight budget: streamed geometry in chunks of 512 KB instead of 2 MB, and from 85% of the budget on the emptiest heap's chunks move into the holes of the others, so it can be given back. `heap_holes_mb` and `tidied` in the `shelf:` lines |
| `LARP_SHARED_CORNERS` | Our copy of the ray traced triangles' positions keeps each corner once and three numbers a triangle, where that is smaller, instead of three corners a triangle. The six programs that read it are compiled with the engine, which writes this layout only if the installed ones are those. `rt_positions_used` in the memory summary. From Prosecco 6.0.0, GPL-3.0 |
| `LARP_D16_BIAS` | The console's 16-bit depth with stencil is kept in a 24-bit format here, where the same depth bias moved shadows 256 times less. It is scaled to the console's. Found by LARP More Better (v0.8.1), by way of Prosecco 6.0.0, GPL-3.0 |
| `LARP_STEADY_SYNC` | VSync, no frame generation, a cap that divides the refresh rate: the sync interval stays the same while the adaptive pacer has the pace. Upstream changes it twice, and each change can stall the next presents for 50 to 100 ms |
| `LARP_ALLOCATOR_RESETS` | Command allocators are released after this many resets (900), and when unused for 600 frames. Upstream keeps them for good on Windows |
| `LARP_POOL_SQUEEZE` | Cards under 10 GB: the previous scene colour shares pool memory (up to 240 MB). Off if water shows blue or cyan patches |
| `LARP_RT_COMPACT_PREBUILT` | Compacts the ray-tracing structures rebuilt from the game's own. Upstream keeps it off on RTX 50 after lost devices |
| `LARP_CLAIM` | Reserves VRAM with Windows for the game |
| `LARP_RESIDENCY_IDLE_LOW` | Idle textures get the lowest residency priority, so Windows moves them first |
| `LARP_MEMORY_AHEAD` | The next heaps of textures and buffer copies are made on a thread of their own, while VRAM is under its target. From vodka#5192 (libang18), opt-in there |
| `LARP_HEAP_PASS_HELPERS` | 64 or more buffer views to remake in one pass (a weapon raised) are shared with 2 to 6 helper threads. From vodka-rdna 1.4.1-pre.4 (VGLALALA) |
| `LARP_SKIP_AIM_PREFETCH` | The game's extra scene range while aiming is left out. Game build 1.0.2.1 only. From vodka#5190 (Gean Pedro da Silva) |
| `LARP_SUBMIT_AHEAD` | Queue submissions on their own thread |
| `LARP_QUEUE_COALESCE` | Merges neighbouring submissions |
| `LARP_STRIPED_SWEEP` | Descriptor cleanup split over passes |
| `LARP_UPLOAD_TAILS` | Reuses the end of upload buffers |
| `LARP_TEXTURE_AT_CACHE` | Per-thread texture lookup cache |
| `LARP_CBV_SCRATCH_REUSE` | One reused scratch buffer for draw constants |

`LARP_TAP` logs a `tap:` line every 30 seconds: the VRAM in use that nothing in the layer names, how it changed, and what
may feed it. `LARP_FG_YIELD=1` (off by default) makes frame generation give its memory back while VRAM is over 98% full.

`LARP_STALLS` logs a `stall:` line when a submission waits over 25 ms for the threads that translate lists.

`LARP_SIGHT=1` (with it, off by default since 1.8) logs `sight:` lines: every thread's stack during such a wait, at most 60 times a run, from a minute after the start.

A `hitch:` line (a long frame) now has the heap pass's time, and a second line splits the preparing. `LARP_LOG_HITCH_DETAIL=0` leaves that out.

`LARP_OBJECT_DIRECT=1` (off by default since 1.8: about 20 stalls a minute with it on, near none without) writes buffer
objects straight into VRAM.

`LARP_CARD_TIMES=1` (off by default, costs some speed) logs the card's time by what ran, the 40 heaviest steps of a frame.

`LARP_TEXTURE_LEAK_FIX` (new in 2.0.1, from PengVIn 0.3.1): textures under 64 KB that ask for 2 MB pages of their own are refused them, so the
game takes them from its heap and frees them later. Given the pages, it never did. `texture leak:` lines count them.

`LARP_QUEUE_GUARD` (on by default, new in 2.7, `0`: off; not proven): nothing is sent to the graphics queue during a present, against the NVIDIA driver crash at
`nvwgf2umx.dll+0xb1722c` (driver 621.47). The idea is larp #5673's, there for frame generation. `queue guard:` lines count how often the two met (`crates/larp-gpu/src/queueguard.rs`).

`LARP_STOP_REBUILDS=1` (off by default, new in 2.7): Vodka's `LARP_D3D12_BG_MODE=no-work` as a switch, against the crash at `nvwgf2umx.dll+0xfd8ab9`. Needs Windows' Developer Mode.

`LARP_LAZY_WAITS=1` (off by default, new in 2.0, which crashed with it; mended in 2.0.2, not proven): a wait of the game's for one buffer stops the card only once a job
touches that buffer, and one stop serves all waits due by then. The rules and the one thing it cannot see are at the top of
`crates/larp-gpu/src/lazy.rs`. A `lazy waits:` line counts the stops saved.

`LARP_JOBS`, `LARP_JOBS_SIGHT`, `LARP_JOBS_BODY`, `LARP_JOBS_DRAWS`, `LARP_JOBS_REST` (`=1`; all off by default, new in 4.17): jobs of the game's own processor
work done by faster code with the same results, from PengVIn's Unstable branch (commit 628b3745, GPL-3.0-or-later; `apps/larp/src/jobs`). Each function is compared
before it is replaced; where it differs the game keeps its own (`keeping the title's own` in the log). `jobs:` lines say how many places each group took. The first group,
and what is hidden behind what in the second, gave the same bits as the game's own functions on random input. The third mostly fetches ahead of the game's own
functions. The last two were only compared, not run. Since 4.18 without `lanes` and `waits`, which change the order of the game's own jobs.

`LARP_HELP=1` (off by default, new in 4.16, not proven; `LARP_HELP_TURNS=1`: in turns with plain frames): `larp-submit-ahead` translates queued lists while it
waits for the translators and all of them are busy. Before, it slept there some 8 ms a frame (`crates/larp-gpu/src/submitahead.rs`).

`LARP_FAST_LIST` (new in 4.20; `0`: never, `1`: again; else once, while there is no `fast-shaders.txt` beside the launcher's settings): the title has its shaders
compiled twice, for a fast path we refuse and for the fallback we run. The file lists both with their hashes, so that each can be matched with the other, and
`fast shaders:` in the log names those PengVIn has written by hand (`crates/larp-gpu/src/fastlist.rs`). No picture or speed changes; it adds a little to one load.

`LARP_TEXTURE_HELP` (on, new in 4.28, not proven): textures the sending thread finds unread are read by up to three helpers beside it, and bursts of 12 new
textures and more are made by helpers too (64 before; `crates/larp-gpu/src/texevents/help.rs`). `texture help:` lines count them, and `stages:` has the textures
step in four: copies, reads, upkeep, slots. `LARP_CARD_FIRST=1` (off, new in 4.28, not proven): queues of high priority and a high class with the card's
scheduler (`crates/larp-gpu/src/cardfirst.rs`, after bandaid).

Not taken from larp frontier RC9: Loom's shorter waits between compute jobs (`LARP_LOOSE_TURNS` shows no more than nothing to win here), its range lock and
vehicle pool guard (the hook `range allocator slot lock and free-node guard` closes that race already).

`LARP_HEAP_DIRECT_TURNS=1` / `LARP_HEAP_DIRECT=1` (off, new in 4.27; one run on an RTX 5060, 30 turns: 0.46 ms ±0.28 a frame, low FPS 17.2 to 20.0; as one job: slower): the title's descriptor heap lies in card memory the processor maps
and is written in place where that is safe, not by some 1,800 copies a frame that every submission waits behind (LarpCity #5707, vodka-rdna #79;
`crates/larp-gpu/src/heapfeed/direct.rs`). Needs Resizable BAR and Windows 11 24H2. `LARP_HEAP_SCATTER_TURNS=1` / `LARP_HEAP_SCATTER=1`: the copies as compute jobs.
`LARP_PROVEN` (on, NVIDIA alone): 18 compute programs written the way that won their race on an RTX 5060, by a tenth to two fifths, with the same results
(`crates/larp-shader/src/emit/tricks.rs`); since 4.28 five surfaces too. `LARP_PARTS_TURNS=1` races the twelve dearest surfaces likewise. Raced on the 5060 and taken out: leaving out triangles too small to show (4.71: nothing gained, looked bad), handing each triangle over once in place of twice (4.73, 30 turns: 0.4 ms slower), leaving out draws that lately showed nothing (4.74, 28 turns, a million draws: 0.1 ms, error 0.2). What is hidden costs the card nothing to speak of. `LARP_DRY_ECHO=1` (off): the console's reverb gives
the sound itself with its echo, as PengVIn 0.3.1 has it.
`LARP_FAR_SPARKLE=1` (off by default, new in 4.21, not proven): the flakes in the cars' paint end at a quarter of themselves on far cars; the game fades them by
its own rule and works them out until a hundredth is left. `LARP_JOIN_READS=1` (the same): memory reads that lie beside each other become one, those too that are
each held inside their buffer by a check (`crates/larp-shader/src/emit/bitcode/opt/join.rs`). Of 148 programs written both ways each output comes from the same
reads, 12% fewer of them. `LARP_PARTS_TURNS=1` (a test): both on the four car paint programs, in turns with plain frames, by the card's own clock (`parts:` lines,
`crates/larp-gpu/src/parts.rs`). 4.20 left parts of that paint out: plain colour saved 1.3 ms, a third of its memory reads 0.5, textures nothing.

Softer lights (new in 4.29, in `shaders/replace/7c649c422f6208e4.pixel.hlsl`): at night, white and the green-white of street lamps are pressed down in the final grade; warm, red and blue lights and the day are as they were. A chosen look, not the console's.

`LARP_ALIAS_SYNC=1` (off, new in 4.30): a texture that takes shared memory into use waits for the work before it (Shiraz 2.1, after dagorhir 03af73832); against flickering shadows.

`LARP_VIEWS_AHEAD` (on unless `0`, new in 4.30): the look half of the heap buffer views pass goes ahead of the frame on a thread of ours (`viewsahead.rs`); what it asks of memory stays in its place. `views ahead:` every 10 s in the log.

`LARP_DRIVE_BENCH=1` (off, new in 4.29): the self-driving test of DropItLikeItsHot 1.5 RC9 (GPL-3.0-or-later; `larp-hle/src/benchfly.rs`): loads the save, noon, two laps of one
4.7 km loop at 20 m/s. A line a lap in the log (`drive bench: lap`), every frame in `logs/bench/frames.csv`. It moves the player and writes to the game's memory only after checking the build's bytes.

`LARP_RT_COUNTS_ON_CARD` (on unless `0`, new in 4.29): what the ray tracing replacements count lies in card memory, not the PC's (larpcity/larp #2335, as LarpCity Neo
carries it). At most 0.1 ms on Series S.

Bounced light in halves (raced in 4.30, in since 4.31 with `LARP_PROVEN`): the halves of a console wave go apart in `IrradianceCache_Shade`: 0.32 to 0.27 ms a frame, give or take 0.005.

Tried in 4.64 and 4.65, taken out after: leaves drawn twice, their depth first and then the paint of what is in front. The card stopped
responding in the first frame of it (RTX 5060, driver 621.47), over draws that take some 0.6 ms a frame.

Tried in 4.63, taken out in 4.64: a job beside the draws, on the compute queue (cost 2.4 ms of its 4.2 there and 2.7 between frames, give or take 0.4: nothing to overlap for), and the shared pictures in one piece in place of tiles (650 MB more, no faster).

`LARP_LOOK=1` (off by default, new in 4.61) changes nothing and logs, twice a minute (`look:` lines, `crates/larp-gpu/src/look.rs`): pictures nothing uses and whether a descriptor still shows them, what the pictures begun anew each frame would take if those never needed at once shared memory, and how many bound pipelines differ from another in fixed state only.

The launcher asks for these unless they are turned off on Engine > Permanent, since 4.32: `LARP_CARD_FIRST`, `LARP_CALM_ROAD`, `LARP_SNAPSHOT_SCATTER`, `LARP_HEAP_DIRECT`, `LARP_DRY_ECHO`, `LARP_LAZY_WAITS`, `LARP_HELP`, `LARP_CARRIERS`, `LARP_LEAVES`. Since 4.35 `LARP_JOBS` too: over the self-driving test 39.9 FPS and 26.0 at the 1% low with it, 38.8 and 25.4 without.

Guided builds (new in 4.37, not proven): `LEARN FROM A DRIVE.bat` builds a core that counts which of its own code runs. After a drive with it `BUILD MOONSHINE.bat` builds the core from those counts (LLVM's profile-guided optimization, as Vodka's own releases are), and so does every later build, from `D:\Moonshine\learn`. Delete that folder for ordinary builds. The log's first line says `kind="learned"`. Since 1.0.2 the public installer is built from the same counts (`MAKE INSTALLER.bat` stops if there are none that fit): whoever installs it need not drive.

Controllers from Vodka 0.9.2, in 4.38 (F10 > Controller and DualSense, on every system): DualSense over USB and Bluetooth with its triggers, haptics, light bar, touchpad and speaker, buttons moved to other actions, and prompts that follow the device last used. By twinsticks, on Chris346logo's dualsense-ps5-parity, with key and mouse drawings by xafters. The F10 key, the window's place and the low-memory reserve stay as they were here.

From Vodka 0.9.2, in 4.37: a readback waits for the shader writes before it.

`LARP_LEAN_COMPUTE=1` (off, new in 4.36, not proven): the same for compute, but for the four programs whose replacements name their promoted views. Not with `LARP_LEAN_DRAWS=0`.

`LARP_LEAN_DRAWS` (on by itself since 4.84, `0` without; new in 4.35, and from 4.36 to 4.83 asked for by the launcher when it started the game: 41.2 FPS and 28.5 at the 1% low with it, 39.9 and 26.0 without): drawing stages take their table views from the lists alone and no longer from the root as well; compute stays as it is. The binding took some 9 ms of the translators' ~130 ms a frame (4.31's sampler), spread over their threads. The same as `LARP_PROMOTE_TABLE_SRVS=cs`. Changes the shader cache's key.

`LARP_DRAW_FIRST=1` (new in 4.33, off since 4.35, it changed nothing): a translator that is waited for runs at highest priority, and the title's own threads get above normal at most (before only with 12 logical processors and fewer).

`LARP_CUT_LISTS=1` (new in 4.32, off since 4.35, it made the 1% low worse): title lists of 320 draws and more are cut into pieces while the title records them, and each piece is translated by a thread of its own (`list/thin/cut.rs`). A number of 64 and more is the limit.

`LARP_LAZY_WAITS` asks for its views from a memory of its own since 4.32 (it took 7.9 ms of the translators' time a frame).

`LARP_CPU_SAMPLE=1` (off, new in 4.31): DropItLikeItsHot's CPU sampler; with the self-driving test over its second lap, into `logs/bench/cpu-sample-*.txt`.

`LARP_OWN_LIGHTS=1` (off by default, new in 4.26, not proven): 686 programs that light points of bounced light and what reflections hit have each lane walk its own
lights, not the lights of its whole wave (`crates/larp-shader/src/emit/bitcode/opt/own.rs`); `IrradianceCache_Shade` loses six barriers for every light with it.
`LARP_OWN_LIGHTS_TURNS=1` races them against the title's own in turns of 24 frames (`own lights:` lines, `crates/larp-gpu/src/ownlights.rs`).
Also in 4.26: `stall:` lines name the recordings a wait was for; command allocators are not released any more on Windows (it never gave memory back); the zeros behind small
copies are written in one go where they are still copies (Vodka 0.9.1, `LARP_SNAPSHOT_WIPE=0` turns it off).
`LARP_BOUNCE_COUNT=1` (off by default, new in 4.22): `bounce:` lines have the lanes the card ran for each step of the bounced light, those that check old light and
those that work it out again among them (`crates/larp-gpu/src/bounce.rs`).

From Vodka 0.9.1, in 4.22: leaves that fade between detail levels run the title's own program where the handwritten one is on (they were drawn whole);
`LARP_CALM_ROAD=1` (off by default): the concrete road's normal maps without the upscaler's bias (`shaders/replace/d4f7cbbbf181e452.pixel.hlsl`);
since 4.25 its fine tiled grit too, the likely rest of the glitter (one drive with the grooves alone: much better, not gone);
`LARP_SNAPSHOT_SCATTER=1` (off by default): one dispatch for a list's snapshots of constants (`crates/larp-gpu/src/host/fedscatter.rs`).
New in 4.24: the launcher opens with two moons over water and 3.5 seconds of sound (`launcher/src/intro.ts`; the track is the owner's own choice, not under this licence). Off in Settings, Launcher.
Mended in 4.23: the build only ever installed the two leaf shaders, so 4.21's five local shadow shaders and 4.22's road shader were compiled and never reached the game.
Those in `shaders/moonshine-shaders.txt` are installed now, and the files they replace are kept in `shader-replace-vodka`.

From Vodka 0.9.1: the order of texture loading while driving (`LARP_DRIVE_STREAM=0` turns it off), and the fix for dark 8x8 tiles in local shadows (five programs
in `shaders/replace`).

`LARP_JUDGE=1` (off by default, new in 4.14, a test): the 60 dearest compute programs are written in seven other ways (`crates/larp-shader/src/emit/tricks.rs`)
and raced on this card. A way with other results is out, and winners are raced again before they are believed. The picture stays the game's. `judge:` lines have
the results (`crates/larp-gpu/src/judge.rs`). Off while the lab runs. `LARP_CARRIERS_TURNS=1` is `LARP_CARRIERS_TEST=1` under a name the consoles' presets take.

`LARP_LOCK_30=1` (off by default, new in 4.13, which did not hold it; mended in 4.15, not proven): 30 frames a second, evenly, nothing drawn less. `LARP_EVEN_FRAMES=1` (the same; `LARP_STEADY` until 4.22, by mistake the texture rule's name too): frames go out as the
card finishes them, at no fixed rate (tested once: no steadier). Both turn on frame pacing and `LARP_RUN_AHEAD` (`crates/larp-gpu/src/boost.rs`).

`LARP_LOOSE_TURNS=1` (a test, new in 4.13; `LARP_LOOSE=1`: always, risky): in turns, compute jobs do not wait for the textures of those before them. The picture may flicker. Tested
once: -0.26 ms ±0.51, nothing. What it saves is the most that work on those waits (some 500 a frame) could.

`LARP_BOOST=1` (off by default, new in 4.12, not proven; the switch on Home): holds `LARP_BOOST_FPS` (Series S 45, the other consoles 30, a PC its own rate).
While frames come late, small things far away keep down to 75% of their distance and car models down to 60%; both come back once it is calm. Big things keep
theirs, and the picture's resolution is not touched. Frame pacing is on with it, and Windows' High performance power plan while the game runs
(`launcher/src-tauri/src/boost.rs`, put back after). `LARP_BOOST_TURNS=1` measures it. `boost:` lines say how often it was needed (`crates/larp-gpu/src/boost.rs`).

`LARP_GAME_LANE=1` (off by default, new in 4.11, not proven): the game's own second lane, compute on a queue beside the draws, which Vodka turns off for more
recording threads (`LARP_SUBRENDER_WORKERS` is ignored: the game keeps its 5). `LARP_LANE_TRUST=1` drops the waits between the two queues that are ours and not
the game's. `LARP_GAME_LANE_TURNS=1` tries both in turns with plain frames; `LARP_GAME_LANE_ALL_TURNS=1` also tries jobs the game can send there and does not.
`second lane:` lines count what each did (`crates/larp-gpu/src/lane.rs`, `apps/larp/src/gamecode.rs` `mod lane`). Game version 1.0.2.1 only.

`LARP_BESIDE_TURNS=1` (a test) and `LARP_BESIDE=1` (off by default), both new in 4.77, not proven: the second lane with all of our recording threads. The game has
twelve places for contexts, and eight threads leave three for the lane; those are lent to whichever job needs one (`apps/larp/src/beside.rs`, from CoinTosser's
Hustler 2.1, `engine/beside.rs` and `engine/order.rs`, GPL-3.0-or-later). The two queues
wait for each other only where the game says so. In 4.77 (RTX 5060, two laps, 19 turns) that was 0.16 ms ±0.22 faster, the 1% low 29.2 FPS against 27.5, 2 long
frames in 19 turns against 20 in 59; with the layer's waits as well it was 0.35 ms ±0.26 slower and the 1% low 23.6, so that way is gone. The water's work (0x4400)
stays with the draws, as we split that job. `beside the draws:` lines count.
Tried in 4.77, taken out in 4.78: naming the work of texture changes the game says "anything" of (`LARP_EXACT_WAITS`). It never says that: 0 of some 1,900 a frame.
`LARP_LONG_LISTS_TURNS=1` (a test, new in 4.78): only lists of 640 draws and more are cut (`LARP_CUT_LISTS`, `list/thin/cut.rs`), in turns with plain frames.

`LARP_CHANGED_TURNS=1` (a test, new in 4.81) and `LARP_CHANGED=1` (off by default, not proven): of a buffer the game writes again only the 4 KB blocks that changed go to the
card (`crates/larp-gpu/src/shadow/changed.rs`). Before, some 16 MB a frame went up whole, and five submissions a frame stood behind it. `only changes sent` lines count both.
`LARP_AMER_TURNS=1` (new in 4.83: in turns with plain frames, each such pipeline made twice) and `LARP_AMER=1` (all the time; new in 4.82), a test, not proven: 21 shaders of Moriz Brasco's Amer 6.0.4 (GPL-3.0-or-later, github.com/MorizBrasco/amer) in place of translated ones: car paint, main
lighting, cutouts in depth, people's meshes, fog, culling (`shaders/amer`). One that does not fit is refused in the log and the translation stays.
`LARP_ECHO=1` (off by default, new in 4.81, on with that test): half a second in ten, counts how many draws and compute jobs were there in the two frames before, by
what of them is the same (`crates/larp-gpu/src/list/thin/echo.rs`, `echo:` lines). It changes nothing: it is to say whether kept translations are worth writing.
Since 4.81 `LARP_BESIDE_TURNS` and `LARP_LONG_LISTS_TURNS` are off the launcher's page: tested twice, nothing won.

`LARP_DLSS_STABILISE=1` (off by default, new in 4.9, from LarpCity 1.4-rc.3; `strong`: on more of the picture): takes out the fine grain the game's half-size
ray-traced shadows and reflections leave, which DLSS keeps as detail. Runs between DLSS and the sharpening (`crates/larp-gpu/src/stabilise.rs`).

`LARP_CAR_MODELS=1` (off by default, new in 4.10, not proven; `LARP_CAR_MODELS_TURNS=1`: in turns with plain frames): a car takes each simpler model of
its own at 60% of the game's distance (`LARP_CAR_MODELS_NEAR`). Needs `LARP_BIG_SHARP`, which has the place where levels are picked. Game version 1.0.2.1 only.

`LARP_CAR_PAINT=1` (off by default, new in 4.9, not proven; `LARP_CAR_PAINT_TURNS=1`: in turns with plain frames): cars beyond half their own detail
distance get `vehicleFarAway`, a paint of the game's own that nothing in it asks for, 46% fewer steps than the full one. Cars with a livery keep the game's
choice. `LARP_CAR_PAINT_NEAR` sets the half. Game version 1.0.2.1 only (`apps/larp/src/gamecode.rs`, `mod paint`).

`LARP_WAVES=1` (off by default, new in 4.8, not proven; `LARP_WAVES_TURNS=1`: in turns of 4 seconds with plain frames, and a `lab:` line says what it
saves): a compute job that must wait for another is held, with all it was given, and those behind it that wait for nothing go first. The held run
together behind one stop. The game's own waits say which jobs may trade places. `lazy waits:` counts the jobs held and the waves. Rules in `crates/larp-gpu/src/lazy.rs`.

`LARP_LAB=1` (off by default, new in 1.9.2, a test and not a mode to play with): risky ideas take turns of 4 seconds with plain
frames, and `lab:` lines say what each saves a frame. (1.9.2's `wild`, no waits before compute, hung the card at once: gone.)
The ideas are listed at the top of `crates/larp-gpu/src/lab.rs`. The first 60 seconds in the world are plain. With it `joins:` lines count the draws that could be one, and
`twins:` lines name the game's shaders PengVIn 0.3.1 has versions of (`crates/larp-gpu/src/joins.rs`).

`LARP_CUT=1` (off by default, new in 2.4, in smaller pieces since 2.6; a test, not for play): full-screen effects, see-through draws, other solid draws, draws to small pictures, depth and materials are left out in turns of
4 seconds between plain ones, and `lab:` lines say how much shorter the frames were (`crates/larp-gpu/src/lab.rs`). In place of `LARP_LAB`'s ideas.

`LARP_FREEZE=1` (off by default, new in 2.5; a test, not for play): in turns, draws colour one pixel only, and compute passes that trace rays, the big ones,
the small ones and the indirect ones stand still. Only passes that write textures alone are left out; `lab passes:` lines count them and the ones
that run on, so what a kind costs is at least what is shown. Building the ray tracing structures goes on. In place of `LARP_LAB`'s ideas and `LARP_CUT`'s cuts.

Fixes in the game's own code, new in 3.1 (`apps/larp/src/gamecode.rs`, from PengVIn 0.3.1, larp-more-better, mythical-larp and VIne-xmem): `LARP_GAME_SPIN`,
`LARP_GAME_MARKS`, `LARP_WORKER_ORDER`, `LARP_STEADY_CULL`, `LARP_LOAD_GUARDS`. On unless `0`; game build 1.0.2.1 only; each compares the game's bytes first.
`game code:` lines say which are in. New in 4.65 (`apps/larp/src/gamecode/crash.rs`, from PengVIn 0.3.2), seven guards against crashes and hangs of the game's own,
all off since 4.66, as the game froze for a moment more often with them: `LARP_GUARDS=1`, or one alone: `LARP_GUARD_HITS`, `LARP_GUARD_LOOKUP`, `LARP_GUARD_LEGS`, `LARP_GUARD_CLOTH`, `LARP_GUARD_TASKS`,
`LARP_GUARD_WORLD_CLEAR`, `LARP_GUARD_CAR_DETAIL`. `constant heap:` lines say how near the game's heap for shader constants comes to its end.

`LARP_BIG_SHARP` (3.7, on unless `0`; game build 1.0.2.1): with `lod_scale` under 1, models with a bounding radius of 1.5 m and up
(`LARP_BIG_SIZE`) keep the detail they have at 1, and so do the distances at which objects give way to their far stand-ins, except those of
objects that have none. The vehicle bias below is then not used. `big things:` lines count the models.

Weather (4.72): `LARP_WEATHER_FIX=1` (sov87's fix for the weather this game version gets stuck on) is now on in the launcher by default, and turned on once in every profile made before; not in a self-driving test. `LARP_RAIN_NOW=1` (a test, off): a storm comes after a minute without a mission and stays five. The log says `weather: now` at each change, with what holds it, and `weather: falling rain is painted` when drops are drawn. 

`LARP_CLEAR_CARS` (3.5, on unless `0`): with `lod_scale` under 1 and no `vehicle_lod_bias` of your own, the bias is set to
`1 / lod_scale - 1`, so vehicles keep the distances they have at 1. The game gives a vehicle model its distances as it
loads, so a change made while playing reaches only the models loaded after it. Logged as `clear cars`.

`LARP_HOT=1` (off by default, new in 3.3): after a minute in the world, a minute of looks at which code uses the processor, saved to one file on this PC
(`crates/larp-gpu/src/hot.rs`).

`LARP_COLLECT=1` (off by default, new in 3.1): saves the shader programs a run used to one file on this PC (`crates/larp-gpu/src/collect.rs`).

`LARP_LEAVES=1` (off by default, new in 3.7, NVIDIA only): Vodka's two hand-written leaf shaders, retired there for black and red plants, with their
root constants read as the translation reads them. (Until 4.6 the build did not install them: the switch did nothing.) `tools/shader-check` runs both versions on the same made-up pixels and compares what they write.

Tried in 4.55, taken out in 4.57: cable and tree clusters off the screen ending at their positions (`LARP_CLUSTER_CULL`: a stretch of tree draws took
0.20 ms instead of 0.06, of cable draws 0.13 instead of 0.09, where draws left alone took the same), and a core to itself for the main thread
(`LARP_MAIN_CORE`: 1.5 ms a frame slower, give or take 0.8).

`LARP_RUN_AHEAD=1` (off by default, new in 4.7, not proven): the title's presents go into `larp-submit-ahead`'s line as well, so its main thread starts the
next frame while the last is still being prepared and sent. One present ahead at most, in the world only (`crates/larp-gpu/src/submitahead.rs`).

`card sorts:` lines (new in 4.7, with `LARP_CARD_TIMES` or the profile's twenty seconds) sum the card's time by what the work is for.

`LARP_CARRIERS=1` and `LARP_CARRIERS_TEST=1` (off by default; Vodka's, unmeasured there; the test is new in 3.6): recordings of one submission share a
host list, all the time or in turns of 4 seconds. `lab:` lines give the milliseconds saved, `carriers a frame:` how many share.

`LARP_STAGES` (on unless `0`, new in 3.8): `stages:` lines say what the thread that hands work to the card did, in milliseconds a frame, and in each
frame that stands out.

`LARP_SMALL_CONDITIONS` (on unless `0`, new in 3.9): conditions the shader translation would write as long chains of choices are written in an order that
keeps them short (`crates/larp-shader/src/structure/small.rs`). The answer is the same.

`LARP_CARD_PACE=1` and `LARP_CARD_PACE_TEST=1` (off by default, new in 3.9): the frame pacer lets no frame out sooner after the last than the card
finishes them while it is behind, all the time or in turns of 4 seconds. `lab:` lines give the time saved and `uneven_ms`, how much one frame's time
differs from the next. Their low rates no longer count the minute before the test starts.

The launcher turns `LARP_CARD_PACE` on for every profile since 4.54 (Permanent tab). Until 4.49 `LARP_CARD_PACE` did nothing with "Smooth frame pacing" off. Now it brings the pacer with it.

F10 has an Exit tab (3.9): two presses end the game as closing its window does.

In 4.3 it also times the card's steps for twenty seconds of them (the `LARP_CARD_TIMES` lines).

`profile:` lines (new in 4.2, on unless `LARP_PROFILE=0`): where the translators and the submitting thread are, by 18,000 looks at one of them at a time in frames of
8,000 draws and more. It ends by itself after about a minute of those. Places are `core+rva` for `moonshine_core.pdb`.

`slow recording:` lines (new in 4.29, on with `LARP_STALLS`): a recording that took a translator 15 ms and more is told of by what it was made of, by
kind of call and by pipeline, from its fifth millisecond on (`crates/larp-gpu/src/list/thin/slow.rs`).

`translators:` lines (new in 3.10, with `LARP_STAGES`) add up every wait for the translators, for plain frames and each idea in turns by itself: how long,
what share of their time at work the translators really had a processor (`ran_percent`), and what they stood at (`crates/larp-gpu/src/waits.rs`).
The tests `LARP_CARD_PACE_TEST`, `LARP_HERD_TEST` and `LARP_CARRIERS_TEST` can now be on together: they take turns.

`lod_scale` from the settings file now counts from the start (3.11, with `LARP_BIG_SHARP`): the game put 1 back as its world started, until the setting
was changed in F10. `big_detail` (3.13, F10 > Tree and vehicle distance, live): big things keep
their detail that many times as far as at 1.

Home > Play as (3.12, `launcher/src/consoles.ts`): Series S, Series X, PS5 and PS5 Pro, a click each. Each has a settings profile by its name with every
picture setting at the game's own for that console, 720p inside on Series S and 1440p on the others, and DLSS. My settings goes back to the profile before.

A `hitch:` line is also given for a frame half as long again as the usual one and at least 8 ms over it (3.6, at most 600 a run).

`LARP_HERD` (new in 3.4, on unless `0` since 3.13) and `LARP_HERD_TEST=1` (off by default): the driver's background shader rebuilds run on one or two cores only, all the time or in
turns (`crates/larp-gpu/src/herd.rs`). `herd:` lines say how much of the processor they take. No Developer Mode needed.

`LARP_COARSE_TEST=1` and `LARP_COARSE=1`: pixel programs run once for a block of pixels. Saved nothing in 3.3 and made roads shimmer; not in the launcher.

`LARP_PAINT=1` (off by default, new in 3.0; a test, not for play): in turns, the materials run a pixel program that reads nothing, run their own with
samplers that see the smallest copy of each texture alone, or are left out (`crates/larp-gpu/src/plainpaint.rs`). `lab paint:` lines say how many
draws that reached. In place of the three tests above.

`LARP_COUNTS=1` (off by default, new in 2.9; a test): every few seconds the draws of one frame are counted: triangles made and kept, pixels shaded, by
kind of draw, by program and by how depth is tested, in `counts:` lines (`crates/larp-gpu/src/counts.rs`). Expect a small hitch each time.

`LARP_TARGETS_ONCE=1` (off by default, new in 2.3, not proven; the lab's idea now): the card is told of render targets once something is drawn to them
(`crates/larp-gpu/src/once.rs`). `lab stops:` lines count target changes, full waits and texture moves a frame.

`LARP_TRIALS=1` (off by default, new in 2.1, not proven): every 0.3 seconds one compute dispatch is run twice on the same data, timed and compared.
A rewrite in `shader-trial` is raced against the translation; without one a program is raced against itself. The title's own program always runs last,
so its result is the one the game keeps. `trial:` lines have the results (`crates/larp-gpu/src/trial.rs`). Off while `LARP_LAB=1`.

`LARP_SMALL_ON_CARD=1` (off by default, new in 1.9.1; tested once: found nothing to move): copies of game buffers under 1 MB that shaders only read
move from the PC's memory to card memory, at most 24 a frame and only with room. Needs Resizable BAR and `LARP_MEMORY_AHEAD`.
A `ram:` line every 30 seconds says what draws still read from the PC's memory, with the switch on or off.

`LARP_ASYNC_FREE=1` (off by default, new in 1.9; tested once: no gain): the game's async compute runs beside graphics, and waits only
for the layer's uploads it may read, not for every one. It keeps the game's own 5 recording threads, as the game sends no
async compute with more. What a shader picks by a computed index is not seen, so flicker is possible.
`LARP_ASYNC_TEST=1` turns the fewer waits on and off every 10 seconds and logs an `async test:` line with both frame rates.
An `async:` line says what compute waited for.

`LARP_HALVES=1` (off by default since 1.6: textures came late) splits CPUs with two equal halves (5900X): a frame's threads
prefer the first, background work is bound to the other.

`LARP_LIST_HALF_TURNS=1` and `LARP_LIST_HALF=1` (off by default, new in 4.42, not proven): on CPUs with two equal halves (5900X)
the threads that translate the game's lists stay on the second, in turns with plain frames or always. Nothing else is bound. A `lab:` line has the result.
The self-driving test flies higher over the place where traffic killed the player, and leaves out of the scores 3 seconds before to 30 after a death.

`LARP_GAME_HALVES` (new in 4.44; the launcher has it on since 4.48: 1.8 ms a frame on a 5900X) and `LARP_GAME_HALVES_TURNS=1` (its test; after Jaxe's `split_l3`): on CPUs with two equal halves
the game's job workers stay on the first, its recording threads and the translators on the second, in turns with plain frames or always.

`LARP_JOIN_WAKE_TURNS=1` and `LARP_JOIN_WAKE=1` (off by default, new in 4.43, not proven; from Jaxe 2026.12.23.3): as the game's main thread
begins to wait for jobs while some are queued and workers sleep, the game's own code wakes them, in turns with plain frames or always. `join wake:` lines count it.

`LARP_CLEAN_START` (the launcher's own, new in 4.50, on): before Play starts the game, other programs' idle RAM is moved out of the way, as
Hoptimode's "Hop now" does (`launcher/src-tauri/src/platform/windows/clean.rs`). (To 4.65 the card was filled for a moment too. That freed next to nothing, and may have fed the
VRAM Windows' desktop, dwm.exe, never gives back; Home says so once it holds 1.1 GB, with a button to free it since 4.92.) The launcher's log says what it freed. On cards of 8 GB
the System page can also raise the share of the card Windows lets one program use (`pcsetup/vram.rs`): reviewed, one prompt, undone from the same place.

`LARP_IDLE_TARGETS` (new in 4.47; the launcher has it on since 4.48, after one clean run on Series X): images the card draws into that nothing has used for 10 seconds get Windows' lowest
residency priority, like idle read-only textures before, so they leave VRAM first. Their contents are kept. What is so marked (600 MB at most) no
longer counts toward thinning far textures. `idle targets:` lines say how much it is and how often it came back.

No longer on the launcher's page since 4.48, as testing showed no gain (the variables still work): `LARP_LIST_HALF`, `LARP_JOIN_WAKE`, `LARP_TIDE`,
`LARP_CUT_LISTS`, `LARP_DRAW_FIRST`, `LARP_TARGETS_ONCE`, `LARP_JOIN_READS`, and the "in turns" tests of the first two and of the halves.

`LARP_TIDE=1` (off by default since 1.5: it freed almost nothing in play) lets idle textures and big buffers leave VRAM.
Its idea comes from LarpMoreBetter 0.8.1's `trim` (after Kelvaroq's card budget work). This one is
written for this code: it watches the driver's budget each second, and puts a texture back in the layout it left in.

`LARP_SHELF` tests the driver once at the start of a run and stays off if it fails. If the graphics device is ever lost,
`LARP_RT_COMPACT_PREBUILT` stays off afterwards, and `LARP_SHELF` if geometry had been in RAM in that run. The log says so and names the `moonshine-*.off` file to
delete to try them again.

The core is `moonshine-core.exe`. NVIDIA's shader heap profile goes by file name, so Windows asks for admin rights once,
on the first Play. Settings that name an older `vodka.exe` or `larp.exe` beside it move over on their own.
