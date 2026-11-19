# Animations

Humanoid avatars play animation clips from installed packs: a turn clip when they turn, talking gestures while riggy speaks, and now and then an idle clip in silence. Riggy's own idle motion, stance and lip sync stay on top. Without any pack installed, avatars move as before.

## Installing a pack

```sh
riggy install ./Animations/*.fbx
```

Each FBX file becomes one clip, a GLB of the skeleton and its motion. A file whose animation does not move (such as a pack's plain model) is refused. Clips are grouped by pack, named after the first folder above the file that is not called `animations`, `fbx` or similar:

```
~/.local/share/riggy/animations/
  <pack>/
    assets/<clip>.glb
    skeletons/<map>.toml
```

The tray menu opens this folder under Advanced settings → Animations folder.

### Unity packages

```sh
riggy install ./animation_pack_basic_motions.unitypackage
```

A `.unitypackage` is installed whole, as one pack named after the file; Unity is not needed. Each humanoid clip in it (`.anim`) becomes one clip, named after its file in lower case (`Turn Left.anim` → `turn_left`).

A Unity humanoid clip stores muscle values, not bone rotations: how far each joint bends between its limits. Unity turns them into rotations through the Avatar it computes when it imports a character, and that Avatar is not part of the package. Riggy plays the clips on its own Unity rig instead, a T-pose skeleton built by Unity with Unity's default limits, using the same formulas as Unity (see `src/install/unity/humanoid/README.md`). Checked against Unity playing the Basic Motions pack on its own demo character:

- arms, legs and fingers point within 1–3° of Unity's;
- the thumbs within 10–16°, the shoulders within 11–12°, the trunk within 7° and the head within 18°, because the two skeletons are built differently;
- clips Unity plays mirrored (such as Turn Right made from Turn Left) are mirrored the same way.

The install adds riggy's bone map for that rig, `unity_humanoid.toml`, which names `idle` as the neutral clip.

## Bone maps

A clip's skeleton has its own node names. A bone map in the pack's `skeletons/` folder says which node is which humanoid bone, using the VRM 1.0 bone names:

```toml
[bones]
hips = "Hips"
spine = "Spine"
chest = "Spine1"
upperChest = "Spine2"
leftUpperLeg = "LeftUpLeg"
leftLowerLeg = "LeftLeg"
```

Riggy reads a clip through the first map in the folder whose nodes all exist in the clip. When installing, it adds its own map for the skeletons it knows (Motifect, Mixamo-style names, and riggy's Unity rig). For any other skeleton the install prints a hint, and a map written by hand into `skeletons/` takes effect at once. Bones a map leaves out stay still.

Clip and avatar may rest in different poses (an A-pose clip on a T-pose avatar): riggy aligns each clip bone's rest direction with the avatar bone's, and its turn about that direction by a width across it (between the thighs, the shoulders or the knuckles), so every bone points where the clip's bone points and a palm faces where the clip's faces.

Actor and avatar also stand differently: the actor may slouch, keep the hands close to the body, or stand otherwise than an avatar's build and clothes allow. A bone map may name the pack's neutral clip, in which the actor stands still in their natural posture:

```toml
neutral = "idle_neutral"
```

riggy then calibrates every clip of that skeleton on it, for each avatar:

- **Trunk** (hips to head) and **shoulders**: the avatar keeps its own posture and moves only as far as the actor leaves theirs, so a bow or a slump still shows in full.
- **Upper arms** roll about their own axes as the avatar's do at ease in the neutral clip, so shoulder pads and caps face where they face without a clip. Once the elbow bends by more than about 10°, the upper arm rolls further until the forearm lies in the elbow's hinge plane, fully from 25° on, and the thigh does so for the knee: the actor's bone axes differ from the avatar's, and without this a folded arm's elbow bent up to 50° sideways.
- **Arms**: the line from shoulder to wrist hangs out from vertical as riggy's idle holds the arms (`[idle] arm_angle`) where the actor's hangs as in the neutral clip; each arm swings out about the shoulder by the difference, fully while it hangs down and not at all once raised to horizontal, so the hands stay clear of wide hips or a coat.
- **Legs** stay with riggy's stance, which bends them from the clip's pelvis to where the feet stand. The calibration also holds the actor's natural leg turns, so clips that move the legs can keep the avatar's own stance (straight legs, the feet flat or on their toes as the avatar is built). With Advanced settings → "Animations move the legs" every clip moves the legs instead, on the whole body whatever its set's `bones` say, and riggy's stance (weight shift, feet kept on the floor, stepping after a turn) only poses them while no clip plays: in riggy's own idle and turning.
- **Hips and feet**: the hips move as far from their place at rest as the actor's leave their natural place (the rest position moved by `actor.hips_shift`), scaled from the actor's leg length to the avatar's; a weight shift moves the pelvis to the side. Where the clip moves the legs, each ankle is then put where the actor's stands, measured from its place in the actor's natural posture and scaled the same way: thigh and shin turn so the knee stays in the plane the clip bends it in (to the front where the clip's knee is nearly straight, never backwards), the foot keeps its angle, and where a leg cannot reach that far the hips sink. Without this the feet slide by several centimetres, as the avatar's wider or narrower hips carry the legs elsewhere than the actor's; with it they move no more than the actor's (a few millimetres in the Motifect idle clips). Where riggy's stance poses the legs, it bends them to the moved hips and keeps the feet in place.

The arms do not pass through the body. riggy builds the avatar's body from the model's mesh (one shape per bone, from the vertices that bone moves; hair, coat skirts and the bust, which hang on spring bones, do not count) and keeps the arms out of it in two steps:

- **Adapting each clip** when riggy first plays it: an actor with a slimmer body lets the arms sink into the avatar's, often for seconds. Where forearms, hands or fingers go into the trunk in front (arms folded before a fuller chest or belly), riggy turns the arm forward at the shoulder, just far enough; where both arms need it, both by the same angle, so arms that hold each other keep their hold. Where hands, forearms and fingers then go into the hips and legs, or the upper arms into the side of the trunk, riggy swings the arm out at the shoulder. A turn is taken only where it clears the contact within its largest angle (about 35° forward, 40° out); each moves in 0.3 s before and back 0.3 s after, smoothly. riggy's log names each adapted clip and its largest turn.
- **Contact, every frame**, on the finished pose (clip, fades, riggy's own motion, stance): where an arm still touches the body, the joint just above the contact gives way just far enough to keep it on the surface: a finger curls or stretches, the wrist bends (each by up to about 20°), and the shoulder turns the arm for the rest. Only the motion into the body is taken away, so a hand slides along the surface; the skin gives 2 mm, an upper arm resting against the body 1.2 cm. The correction follows within about 0.1 s, so it never jumps.

The figure keeps its balance. riggy estimates the body's centre of mass every frame from the joints, with average shares of the body's mass per segment (trunk, head, arms, legs), and takes the support from the soles' vertices that touch the floor. Where the centre lies outside the middle half of the support, measured front to back, the whole body above the ankles tilts about the ankles' line until it lies on the middle half's edge, by up to 8°, following within about 0.3 s; the feet keep their place and angle. A figure standing flat on its feet is rarely tilted; one on its toes, with a few centimetres of forefoot on the floor, is straightened up whenever its build or a clip leans it forward. A figure whose hips sink below three quarters of their height over the ankles at rest (sitting, kneeling, crouching) rests on more than its soles and is not tilted.

riggy keeps these values in one file per pack and avatar, `<pack>/calibration/<avatar>.toml`:

```toml
neutral = "idle_neutral"
approved = ["idle_neutral"]  # clips checked on this avatar: listed in the tray, played by the behaviour

[actor]
arm_hang = [4.71, 4.52]      # degrees the actor's shoulder-to-wrist lines hang out, left and right
hips_shift = [0.0007, 0.0, -0.0006]  # the actor's mean hips position against the rest pose, in the clip's units (X left, Y up, Z forward)

[actor.posture.chest]        # the actor's natural turn of each trunk, shoulder, upper arm and leg bone against the clip's rest pose,
x = 0.31                     # degrees about X (positive leans forward), Y (turns left) and Z
y = -0.63
z = 0.03

[avatar]
arm_hang = 12.0              # degrees the avatar's arms hang out at ease
```

riggy reads the file as it is and never changes it, so values can be edited by hand. Where there is none, riggy copies its default (`assets/animations/calibration/<pack>/<avatar>.toml`), or, without one, measures the values on the neutral clip (riggy's default Motifect map names `idle_neutral`) and writes them once; after changing `arm_angle` or the neutral clip, delete the file to have it measured again. A file riggy cannot read is reported and its default used until the file is fixed. "Reset to defaults" in the tray puts every calibration back to riggy's default and keeps the old file as `*.old`. For a pack without a neutral clip (or whose neutral clip is not installed) and without a calibration file, riggy calibrates each clip on itself when it plays it: the clip's mean posture stands in for the actor's natural one, so the avatar keeps its own posture and stance (an avatar built on her toes stays on them). A clip in which the actor sits, kneels or lies (the thighs, on average, more than 45° from vertical) keeps only the trunk's calibration; hips and legs follow the actor. This suits clips where the actor mostly stands, such as talking and idling; a lean that lasts the whole clip shows less. Nothing is written to a file.

Where the user has no file yet, riggy starts from its default in `assets/animations/calibration/<pack>/<avatar>.toml`, which keeps the `approved` list when riggy measures the values. A clip missing from `approved` is not offered in the tray's Play animation menu and not played by the behaviour; Advanced settings → "Show not approved animations in behaviour" and "… in the list" lift that.

`[idle] base` in the behaviour file names a clip that loops whenever no other clip plays, in place of riggy's own idle motion (breathing, sway, head drift, arm pose); it blends into its own start over its last `fade` seconds, so the loop shows no seam. riggy's default is the Motifect pack's `idle_neutral`, used where it is approved on the avatar. Clips leave the eyes and the jaw to riggy's gaze and lip sync.

Clips blend into each other bone by bone: the base clip blends in from the rest pose, and every other clip, oldest first, over the pose below it by its share (its fade times its set's `intensity`), each bone's rotation along the shortest arc and the hips' shift in a straight line. A talking clip at `intensity = 0.5` therefore puts the avatar halfway between the base clip's pose and its own; a clip fading out hands its bones back to the pose below. While clips move the torso, the head or the arms, riggy's own breathing, weight shift, head drift and arm pose give way to them there by the same share; the stance, blinking and lip sync stay.

[animation-checks.md](animation-checks.md) lists which clips have been checked on which avatar.

## Behaviour files

`~/.local/share/riggy/behaviour/behaviour.toml` sets which clips an avatar plays and how strongly; Advanced settings → Behaviour folder opens it. A file `<avatar>.toml` next to it changes single keys for one avatar, for example:

```toml
[talk]
intensity = 0.3
```

or `enabled = false` to switch the clips off for that avatar. Changes take effect within a second.

There are three sets, each played only where none of higher priority plays (turn before talk before idle):

|Set|Plays|Own keys|
|---|---|---|
|`[turn]`|while the avatar turns by more than `min_angle` degrees|`left`, `right`, `around` (from `around_angle` degrees on)|
|`[talk]`|while riggy speaks, one clip after another, each from a random place in it|`clips`|
|`[idle]`|in silence, one clip after a random pause|`clips`, `pause = [min, max]` in seconds|

Every set also has:

- `intensity`: how far the avatar follows the clip, from 0 (not at all: the pose below, the base clip or riggy's own motion) to 1 (fully).
- `fade`: seconds a clip takes to blend in and out; a clip that replaces another also fades the other out at least this fast.
- `bones`: `"upper"` (spine, head, arms, hands) or `"all"`. The legs and hips are best left to riggy's stance, which keeps the feet on the floor; with "Animations move the legs" on, every clip plays on all bones.

A clip is named by its file name without `.glb`, or as `pack/clip` where two packs have one of that name. Clips that are not installed are left out, and a set without any plays nothing.
