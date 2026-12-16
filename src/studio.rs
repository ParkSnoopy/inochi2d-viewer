//! Studio exports bake mesh samples but replace coupled motion with independent pendulums.
use glam::{Vec2, Vec3, vec2, vec3};
use inox2d::{params::ParamCtx, puppet::Puppet};

const OUTPUTS: [&str; 15] = [
    "Physics:: Bangs",
    "Physics:: Side Hair Mid",
    "Physics:: Side Hair Tip",
    "Physics:: Back Hair Mid",
    "Physics:: Back Hair Tip",
    "Physics:: Eye Jelly X",
    "Physics:: Eye Jelly Y",
    "Physics:: Lash Wiggle",
    "Physics:: Skirt",
    "Physics:: Ribbon",
    "Physics:: Bust Sway",
    "Physics:: Bust Bounce",
    "Physics:: Ahoge",
    "Physics:: Ear / Fin Bounce",
    "Physics:: Tail Sway",
];

#[derive(Clone, Copy, Default)]
struct Pose {
    head: Vec3,
    body: Vec3,
    position: Vec3,
    gaze: Vec2,
    open: f32,
    breath: f32,
    perk: f32,
}

impl Pose {
    fn read(ctx: &ParamCtx) -> Self {
        let get = |name| ctx.get(name).unwrap_or_default();
        Self {
            head: get("Head:: Yaw-Pitch").extend(get("Head:: Roll").x) * 30.0,
            body: get("Body:: Yaw-Pitch").extend(get("Body:: Roll").x) * vec3(15.0, 10.0, 12.0),
            position: vec3(
                get("Body:: Body Pos X").x,
                get("Body:: Body Pos Y").x,
                get("Body:: Body Lean Z").x,
            ),
            gaze: get("Eye:: Gaze"),
            open: 1.0 - f32::midpoint(get("Eye:: Left:: Blink").x, get("Eye:: Right:: Blink").x),
            breath: ctx.get("Breath").map_or(0.5, |v| v.x),
            perk: 0.1 * (get("Eyes:: Left Eye Smile").x + get("Eyes:: Right Eye Smile").x)
                + 0.28 * get("Eyes:: Starry Eyes").x,
        }
    }
}

#[derive(Default)]
struct Spring {
    offset: f32,
    speed: f32,
}

impl Spring {
    fn step(&mut self, dt: f32, target: f32, force: f32, stiffness: f32, damping: f32) {
        self.speed += dt * ((target - self.offset) * stiffness + force);
        self.speed *= (-damping * dt).exp();
        self.offset += self.speed * dt;
    }

    fn limit(&mut self, bound: f32, bounce: f32) {
        if self.offset.abs() > bound {
            self.offset = self.offset.clamp(-bound, bound);
            self.speed *= -bounce;
        }
    }
}

// Each segment follows its parent's displacement and receives part of its impulse.
fn chain<const N: usize>(
    springs: &mut [Spring; N],
    dt: f32,
    target: f32,
    impulse: f32,
    tuning: [(f32, f32, f32, f32); N],
) -> [f32; N] {
    let mut anchor = target;
    let mut drive = impulse;
    let mut output = [0.0; N];
    for ((spring, (stiffness, damping, reaction, scale)), value) in
        springs.iter_mut().zip(tuning).zip(&mut output)
    {
        let previous = spring.offset;
        spring.step(dt, anchor, drive * reaction, stiffness, damping);
        spring.limit(1.35, 0.2);
        drive = 0.45 * drive + 0.95 * (spring.offset - previous) / dt;
        anchor = 0.85 * spring.offset + 0.15 * target;
        *value = (scale * spring.offset).clamp(-1.2, 1.2);
    }
    output
}

#[derive(Default)]
pub struct Studio {
    active: [bool; OUTPUTS.len()],
    previous: Option<Pose>,
    elapsed: f32,
    bangs: [Spring; 1],
    side: [Spring; 2],
    back: [Spring; 2],
    eye_x: [Spring; 1],
    eye_y: [Spring; 1],
    lashes: [Spring; 1],
    skirt: [Spring; 1],
    ribbon: [Spring; 2],
    bust: [Spring; 2],
    ahoge: [Spring; 1],
    ears: [Spring; 1],
    tail: [Spring; 3],
}

impl Studio {
    pub fn detect(puppet: &Puppet, physics: &[String]) -> Option<Self> {
        // Never displace unknown physics nodes or select a driver by character name.
        if puppet.meta.rigger.as_deref() != Some("Studio")
            || physics.iter().any(|name| !OUTPUTS.contains(&name.as_str()))
        {
            return None;
        }
        // Studio omits parameters with no sampled bindings, including entire axes.
        let mut paired = false;
        for param in puppet.params() {
            if matches!(
                param.name.as_str(),
                "Head:: Yaw-Pitch" | "Body:: Yaw-Pitch" | "Eye:: Gaze"
            ) {
                if !param.is_vec2 || param.min != Vec2::NEG_ONE || param.max != Vec2::ONE {
                    return None;
                }
                paired = true;
            }
        }
        paired.then(|| {
            Self {
                active: OUTPUTS.map(|name| physics.iter().any(|p| p == name)),
                ..Self::default()
            }
        })
    }

    pub fn step(&mut self, ctx: &mut ParamCtx, dt: f32) {
        if dt <= 0.0 {
            return;
        }
        let pose = Pose::read(ctx);
        let outputs = self.simulate(pose, dt.clamp(0.001, 0.05));
        for ((name, value), active) in OUTPUTS.into_iter().zip(outputs).zip(self.active) {
            if active {
                let _ = ctx.set(name, vec2(value, 0.0));
            }
        }
    }

    fn simulate(&mut self, pose: Pose, dt: f32) -> [f32; OUTPUTS.len()] {
        let prev = self.previous.replace(pose).unwrap_or(pose);
        self.elapsed += dt;
        let t = self.elapsed;
        let h = (pose.head - prev.head) / dt;
        let b = (pose.body - prev.body) / dt;
        let p = ((pose.position - prev.position) / dt).clamp(Vec3::splat(-8.0), Vec3::splat(8.0));
        let gaze = (pose.gaze - prev.gaze) / dt;
        let lid = (pose.open - prev.open) / dt;
        let breath = (pose.breath - prev.breath) / dt;
        let wind = (t * 1.45).sin() * 0.042 + (t * 2.7).sin() * 0.014;
        let draft = (t * 1.2 + 0.8).sin() * 0.05;
        let tilt = pose.head.z / 30.0 * 0.72 + pose.body.z / 15.0 * 0.35;
        let hair = (-h.x * 0.017 - h.z * 0.025 - b.z * 0.032) * 16.0 - p.x * 7.5;
        let [bangs] = chain(
            &mut self.bangs,
            dt,
            tilt * 0.68 + wind * 0.75,
            hair * 0.85,
            [(52.0 / 0.8, 6.4 * 0.72, 0.95, 1.0)],
        );
        let [side, side_tip] = chain(
            &mut self.side,
            dt,
            tilt + wind,
            hair * 1.15,
            [
                (46.0 / 0.95, 5.5 * 0.72, 1.0, 0.85),
                (36.0 / 1.25, 4.4 * 0.72, 1.15, 1.15),
            ],
        );
        let [back, back_tip] = chain(
            &mut self.back,
            dt,
            tilt * 0.92 - pose.head.x / 120.0 + draft,
            hair * 0.95,
            [
                (38.0 / 1.15, 5.0 * 0.72, 0.92, 0.85),
                (30.0 / 1.45, 4.0 * 0.72, 1.1, 1.15),
            ],
        );
        let [ahoge] = chain(
            &mut self.ahoge,
            dt,
            tilt * 0.85 + wind * 1.6 + pose.perk,
            (-h.x * 0.024 - h.z * 0.038 + h.y * 0.022) * 18.0 - p.x * 9.0 + p.y * 6.5 + p.z * 3.2,
            [(68.0 / 0.65, 3.6 * 0.72, 1.45, 1.15)],
        );

        let [ears] = chain(
            &mut self.ears,
            dt,
            (pose.breath - 0.5) * 0.14 * 1.1,
            ((-h.y * 0.036 + h.z.abs() * 0.014) * 20.0 + p.y * 7.5 + p.z * 3.8) * 1.1,
            [(88.0 / 0.6, 5.4 * 0.72, 1.25, 1.0)],
        );
        let [eye_x] = chain(
            &mut self.eye_x,
            dt,
            0.0,
            ((-gaze.x * 0.95 - h.x * 0.016 - h.z * 0.018) * 18.0 - p.x * 5.0) * 1.15,
            [(95.0 / 0.55, 4.2 * 0.85, 1.35, 1.0)],
        );
        let [eye_y] = chain(
            &mut self.eye_y,
            dt,
            0.0,
            ((-gaze.y * 0.95 + h.y * 0.018 + lid * 0.55) * 18.0 + p.y * 4.5 + p.z * 2.2) * 1.15,
            [(98.0 / 0.55, 4.0 * 0.85, 1.45, 1.0)],
        );
        let [lash] = chain(
            &mut self.lashes,
            dt,
            0.0,
            (lid * 0.72 - h.z * 0.018) * 16.0 * 1.15,
            [(120.0 / 0.45, 5.8, 1.5, 1.0)],
        );

        let lean = pose.body.z / 12.0 * 0.52 - pose.body.x / 15.0 * 0.25;
        let cloth = ((-b.x * 0.042 - b.z * 0.055 - h.x * 0.008) * 18.0 - p.x * 9.5) * 1.15;
        let [skirt] = chain(
            &mut self.skirt,
            dt,
            (lean + draft * 0.65) * 1.15,
            cloth,
            [(32.0 * 0.9 / 1.45, 4.3 * 0.72, 0.95, 1.05)],
        );
        let [_, ribbon] = chain(
            &mut self.ribbon,
            dt,
            (lean * 1.15 + wind * 1.25) * 1.15,
            cloth * 1.32,
            [
                (34.0 * 0.85 / 1.1, 3.8 * 0.72 * 0.92, 1.15, 0.85),
                (26.0 * 0.85 / 1.4, 3.1 * 0.72 * 0.92, 1.35, 1.2),
            ],
        );

        let wave =
            (t * 1.35).sin() * 0.14 + (t * 0.68 + 1.1).sin() * 0.06 + (pose.breath - 0.5) * 0.12;
        let [_, _, tail] = chain(
            &mut self.tail,
            dt,
            (pose.body.z / 12.0 * 0.48 - pose.body.x / 15.0 * 0.25) * 1.15
                + wave * (0.65 + 0.35 * 1.15),
            ((-b.x * 0.048 - b.z * 0.052) * 16.0 - p.x * 8.5) * 1.15,
            [
                (28.0 * 0.78 / 1.05, 3.4 * 0.72 * 0.82, 0.9, 0.85),
                (22.0 * 0.78 / 1.35, 2.8 * 0.72 * 0.82, 1.15, 1.05),
                (17.0 * 0.78 / 1.65, 2.3 * 0.72 * 0.82, 1.35, 1.2),
            ],
        );

        let [sway, bounce] = &mut self.bust;
        let fx = -b.x * 1.45 - b.z * 1.8 - h.x * 0.25 - p.x * 16.0;
        let fy = b.y * 2.7 + breath * 13.0 + h.y * 0.3 + p.y * 18.0 + p.z * 11.0;
        let steps: u8 = if dt > 0.025 { 2 } else { 1 };
        let sub_dt = dt / f32::from(steps);
        for _ in 0..steps {
            sway.step(
                sub_dt,
                pose.body.z / 12.0 * 0.22,
                fx.clamp(-165.2, 165.2),
                118.0,
                5.2,
            );
            bounce.step(sub_dt, 0.0, fy.clamp(-210.0, 210.0), 150.0, 5.2);
        }
        sway.limit(1.6, 0.3);
        bounce.limit(1.6, 0.3);
        let arc = bounce.offset - 0.12 * sway.offset * sway.offset;
        [
            bangs,
            side,
            side_tip,
            back,
            back_tip,
            eye_x,
            eye_y,
            lash,
            skirt,
            ribbon,
            sway.offset.tanh(),
            arc.tanh(),
            ahoge,
            ears,
            tail,
        ]
    }
}
