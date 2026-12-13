// The rock picture (picture-make.wgsl), with the ground's look (gpu/layouts.ts): rock_fixed of ground/look.wgsl reads
// it. Layer 0 holds faces as wide as high, for rock that lies as the ground does; layer 1 + h the habit h of habits.ts,
// as the rock stands in a wall; the last layer the sward, which sward_at of ground/look.wgsl reads.
@group(2) @binding(13) var rock_picture: texture_2d_array<f32>;
@group(2) @binding(14) var rock_sampler: sampler;

// The steepest slope that the picture holds, as picture-make.wgsl stores it, and the mean of layer 0's hollows: the
// picture's coarsest level holds it, and a change of picture-make.wgsl changes it.
const PICTURE_SLOPE: f32 = 2.0;
const FLAT_HOLLOW: f32 = 0.912;

// The layer of the sward, after the habits', and the means of its hollows and its tones: the picture's coarsest level
// holds them, and a change of picture-make.wgsl changes them.
const SWARD_LAYER: i32 = 7;
const SWARD_MEAN: vec2f = vec2f(0.9255, 0.4235);

// How strongly the picture turns the light of a habit's rock, by the habits of habits.ts: bedded, massive, flaky,
// columnar, soft and chalk.
const GRAINS = array<f32, 6>(1.0, 0.7, 1.2, 1.0, 0.3, 0.5);

// The habit that a lithology's rule names (ground/rules.ts).
fn habit_of(code: f32) -> u32 {
    return min(u32(code + 0.5), 5u);
}
