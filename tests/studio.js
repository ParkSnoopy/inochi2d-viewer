// Run in the viewer page with a fresh Viewer and the bytes of a Studio export.
// Reference: Studio cursor (1, 0.5), default physics, 12 frames at 60 Hz after reset.
function checkStudio(viewer, bytes, name) {
	const model = JSON.parse(viewer.load(bytes, name));
	viewer.frame(0);
	viewer.pointer(1, 0.5, true);
	for (let frame = 1; frame <= 12; frame++) viewer.frame(frame / 60);
	const { values } = JSON.parse(viewer.values_json());
	const expected = {
		"Head:: Yaw-Pitch": [0.65385318, 0.24519494],
		"Body:: Yaw-Pitch": [0.51763377, 0.18389621],
		"Eye:: Gaze": [0.7192385, 0.30649368],
		"Body:: Left Arm": [-0.08173165],
		"Body:: Right Arm": [0.14711697],
		Breath: [0.6780075],
		"Physics:: Bangs": [-0.10605852],
		"Physics:: Side Hair Mid": [-0.11622379],
		"Physics:: Side Hair Tip": [-0.0653411],
		"Physics:: Back Hair Mid": [-0.10942312],
		"Physics:: Back Hair Tip": [-0.0538984],
		"Physics:: Eye Jelly X": [-1.02276838],
		"Physics:: Eye Jelly Y": [-0.19413982],
		"Physics:: Lash Wiggle": [0.07538705],
		"Physics:: Skirt": [-0.4305546],
		"Physics:: Ribbon": [-0.52610326],
		"Physics:: Bust Sway": [-0.41168307],
		"Physics:: Bust Bounce": [0.35487145],
		"Physics:: Ahoge": [-0.30689594],
		"Physics:: Ear / Fin Bounce": [-0.20145984],
		"Physics:: Tail Sway": [-0.11172549],
	};
	if (!values["Head:: Yaw-Pitch"] || !values["Physics:: Bangs"]) throw new Error(`${name}: incomplete fixture`);
	for (const [key, target] of Object.entries(expected)) {
		if (!(key in values)) continue;
		if (!target.every((v, i) => Math.abs(values[key][i] - v) < 0.00001)) {
			throw new Error(`${name}: ${key} expected ${target}, got ${values[key]}`);
		}
	}
	return model.name;
}