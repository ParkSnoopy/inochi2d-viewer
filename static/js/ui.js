const $ = (id) => document.getElementById(id);

const canvas = $("stage");
const fileInput = $("file");
const toastEl = $("toast");
const loadingEl = $("loading");
const loadingText = $("loading-text");
const dropEl = $("drop");

const ui = {
	modelName: $("model-name"),
	modelMeta: $("model-meta"),
	pName: $("p-name"),
	pMeta: $("p-meta"),
	pChips: $("p-chips"),
	params: $("params"),
	paramCount: $("param-count"),
	search: $("search"),
	fps: $("hud-fps"),
	zoom: $("hud-zoom"),
	nodes: $("hud-nodes"),
	panel: $("panel"),
};

let viewer = null;
let rows = new Map();
let drag = null;
const pointers = new Map();

const waitForBindings = new Promise((resolve) => {
	if (window.wasmBindings) {
		resolve(window.wasmBindings);
		return;
	}
	window.addEventListener("TrunkApplicationStarted", () => resolve(window.wasmBindings), { once: true });
});

const nextPaint = () =>
	new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));

function fail(error) {
	const message = typeof error === "string" ? error : error?.message || String(error);
	toastEl.textContent = message;
	toastEl.classList.add("show");
	clearTimeout(fail.timer);
	fail.timer = setTimeout(() => toastEl.classList.remove("show"), 5200);
}

function setLoading(active, text) {
	loadingEl.classList.toggle("hidden", !active);
	if (text) loadingText.textContent = text;
}

/* ---------- startup ---------- */

async function boot() {
	const bindings = await waitForBindings;
	try {
		viewer = new bindings.Viewer(canvas);
		window.viewer = viewer;
	} catch (error) {
		fail(error);
		return;
	}

	resizeCanvas();
	new ResizeObserver(resizeCanvas).observe(canvas);
	window.loadPuppetUrl = loadFromUrl;

	wireUi();
	requestAnimationFrame(loop);
	setInterval(syncValues, 100);
	setInterval(syncStats, 250);

	const requested = new URLSearchParams(location.search).get("model");
	if (requested) {
		loadFromUrl(requested);
	} else {
		loadExample(true);
	}
}

function loop(time) {
	viewer?.frame(time / 1000);
	requestAnimationFrame(loop);
}

function resizeCanvas() {
	if (!viewer) return;
	const rect = canvas.getBoundingClientRect();
	// Composite textures share the canvas dimensions.
	const gl = canvas.getContext("webgl2");
	const limit = gl.getParameter(gl.MAX_TEXTURE_SIZE);
	const ratio = Math.min(window.devicePixelRatio || 1, 2, limit / Math.max(rect.width, rect.height));
	const width = Math.max(1, Math.round(rect.width * ratio));
	const height = Math.max(1, Math.round(rect.height * ratio));
	if (canvas.width !== width || canvas.height !== height) {
		canvas.width = width;
		canvas.height = height;
		viewer.resize();
	}
	fitInsets(ratio);
}

function fitInsets(ratio) {
	if (!viewer) return;
	const x = rectOf(ui.panel).right * ratio;
	const y = rectOf(document.querySelector(".topbar")).bottom * ratio;
	viewer.set_insets(Math.max(0, x), Math.max(0, y));
}

function rectOf(element) {
	if (!element) return { right: 0, bottom: 0 };
	const rect = element.getBoundingClientRect();
	// Hidden when entirely outside the viewport (for example the mobile panel parked below it).
	if (rect.right <= 0 || rect.left >= window.innerWidth || rect.bottom <= 0 || rect.top >= window.innerHeight) {
		return { right: 0, bottom: 0 };
	}
	return rect;
}

/* ---------- loading ---------- */

async function loadBytes(bytes, label) {
	if (!viewer) return;
	setLoading(true, `Loading ${label}…`);
	await nextPaint();
	try {
		const info = JSON.parse(viewer.load(bytes, label ?? "puppet"));
		applyModel(info);
	} catch (error) {
		fail(error);
	} finally {
		setLoading(false);
	}
}

async function loadFile(file) {
	if (!file) return;
	await loadBytes(new Uint8Array(await file.arrayBuffer()), file.name);
}

async function loadFromUrl(url) {
	try {
		setLoading(true, "Downloading puppet…");
		const response = await fetch(url);
		if (!response.ok) throw new Error(`${response.status} ${response.statusText} for ${url}`);
		const buffer = await response.arrayBuffer();
		setLoading(false);
		await loadBytes(new Uint8Array(buffer), url.split("/").pop() || url);
	} catch (error) {
		setLoading(false);
		fail(error);
	}
}

async function loadExample(quiet) {
	for (const url of ["assets/example.inx", "assets/example.inp", "assets/model.inx", "assets/model.inp"]) {
		try {
			const response = await fetch(url, { cache: "no-cache" });
			if (!response.ok) continue;
			await loadBytes(new Uint8Array(await response.arrayBuffer()), url.split("/").pop());
			return;
		} catch {
			/* try the next candidate */
		}
	}
	if (!quiet) fail("No example puppet in assets/. Use Open puppet or drop a file.");
}

/* ---------- model panel ---------- */

function applyModel(info) {
	if (!info) return;
	ui.modelName.textContent = info.name;
	ui.pName.textContent = info.name;

	const people = [info.artist && `art by ${info.artist}`, info.rigger && `rig by ${info.rigger}`];
	ui.modelMeta.textContent = `${info.nodes} nodes · ${info.textures} textures · Inochi2D ${info.version}`;
	ui.pMeta.textContent = people.filter(Boolean).join(" · ") || "No artist or rigger metadata";
	ui.nodes.textContent = `${info.nodes} nodes`;

	ui.pChips.innerHTML = "";
	for (const [label, value] of [
		["params", info.params],
		["nodes", info.nodes],
		["textures", info.textures],
	]) {
		const chip = document.createElement("span");
		chip.className = "chip";
		chip.innerHTML = `${label} <b>${value}</b>`;
		ui.pChips.append(chip);
	}

	buildParams(JSON.parse(viewer.params_json()));
	viewer.resize();
}

function buildParams(params) {
	ui.params.innerHTML = "";
	rows = new Map();
	ui.paramCount.textContent = params.length ? `${params.length}` : "";

	const manual = params.filter((p) => !p.physics);
	const physics = params.filter((p) => p.physics);

	if (manual.length) {
		ui.params.append(groupLabel("Live parameters"));
		manual.forEach((param) => ui.params.append(buildParamRow(param)));
	}
	if (physics.length) {
		ui.params.append(groupLabel("Physics · simulated"));
		physics.forEach((param) => ui.params.append(buildParamRow(param)));
	}
	filterRows();
}

function groupLabel(text) {
	const label = document.createElement("div");
	label.className = "group-label";
	label.textContent = text;
	return label;
}

function buildParamRow(param) {
	const row = document.createElement("div");
	row.className = param.physics ? "param physics" : "param";
	row.dataset.name = param.name;

	const top = document.createElement("div");
	top.className = "param-top";
	const name = document.createElement("span");
	name.className = "param-name";
	name.textContent = param.name.replaceAll("::", " ·");
	const value = document.createElement("span");
	value.className = "param-val";
	top.append(name, value);
	row.append(top);

	const entry = { param, row, value, sliders: [], meter: null };

	if (param.physics) {
		const meter = document.createElement("div");
		meter.className = "meter";
		const fill = document.createElement("i");
		meter.append(fill);
		row.append(meter);
		entry.meter = fill;
	} else {
		const axes = document.createElement("div");
		axes.className = "axes";
		const count = param.vec2 ? 2 : 1;
		for (let axis = 0; axis < count; axis += 1) {
			const tag = document.createElement("span");
			tag.className = "axis-label";
			tag.textContent = param.vec2 ? (axis === 0 ? "X" : "Y") : "";
			const slider = document.createElement("input");
			slider.type = "range";
			slider.min = param.min[axis];
			slider.max = param.max[axis];
			slider.step = "any";
			slider.value = param.defaults[axis];
			slider.addEventListener("input", () => pushParam(entry));
			slider.addEventListener("pointerdown", () => {
				row.dataset.dragging = "1";
			});
			slider.addEventListener("dblclick", () => resetParam(entry));
			axes.append(tag, slider);
			entry.sliders.push(slider);
		}
		row.append(axes);
		row.addEventListener("dblclick", (event) => {
			if (event.target !== row && event.target !== name) return;
			resetParam(entry);
		});
	}

	rows.set(param.name, entry);
	return row;
}

function pushParam(entry) {
	const { param } = entry;
	const x = Number(entry.sliders[0].value);
	const y = entry.sliders[1] ? Number(entry.sliders[1].value) : param.defaults[1];
	viewer.set_param(param.name, x, y);
	entry.row.classList.add("manual");
	renderValue(entry, [x, y]);
}

function resetParam(entry) {
	viewer.reset_param(entry.param.name);
	entry.row.classList.remove("manual");
	for (let axis = 0; axis < entry.sliders.length; axis += 1) {
		entry.sliders[axis].value = entry.param.defaults[axis];
	}
	renderValue(entry, entry.param.defaults);
}

function renderValue(entry, value) {
	const { param } = entry;
	entry.value.textContent = param.vec2
		? `${format(value[0])}, ${format(value[1])}`
		: format(value[0]);
}

function format(value) {
	const abs = Math.abs(value);
	if (abs >= 100) return value.toFixed(0);
	if (abs >= 10) return value.toFixed(1);
	return value.toFixed(2);
}

function syncValues() {
	if (!viewer) return;
	const data = JSON.parse(viewer.values_json());
	const manual = new Set(data.manual);
	for (const [name, entry] of rows) {
		const value = data.values[name];
		if (!value) continue;
		renderValue(entry, value);
		entry.row.classList.toggle("manual", manual.has(name));

		if (entry.meter) {
			const { min, max } = entry.param;
			const span = max[0] - min[0] || 1;
			const fill = (value[0] - min[0]) / span;
			entry.meter.style.width = `${Math.max(0, Math.min(1, fill)) * 100}%`;
			continue;
		}

		if (manual.has(name) || entry.row.dataset.dragging === "1") continue;
		for (let axis = 0; axis < entry.sliders.length; axis += 1) {
			const slider = entry.sliders[axis];
			if (document.activeElement === slider) continue;
			slider.value = value[axis];
		}
	}
}

function syncStats() {
	if (!viewer) return;
	const stats = JSON.parse(viewer.stats_json());
	ui.fps.textContent = `${Math.round(stats.fps)} fps`;
	ui.zoom.textContent = `${Math.round(stats.zoom)}%`;
}

/* ---------- input ---------- */

function wireUi() {
	$("btn-open").addEventListener("click", () => fileInput.click());
	$("btn-example").addEventListener("click", () => loadExample(false));
	$("btn-fit").addEventListener("click", () => viewer?.fit());
	$("btn-reset").addEventListener("click", () => {
		viewer?.reset_params();
		for (const entry of rows.values()) {
			entry.row.classList.remove("manual");
			for (let axis = 0; axis < entry.sliders.length; axis += 1) {
				entry.sliders[axis].value = entry.param.defaults[axis];
			}
		}
	});
	$("btn-panel").addEventListener("click", () => ui.panel.classList.toggle("open"));

	fileInput.addEventListener("change", () => {
		loadFile(fileInput.files?.[0]);
		fileInput.value = "";
	});

	$("tg-motion").addEventListener("change", (event) => viewer?.set_auto_motion(event.target.checked));
	$("tg-follow").addEventListener("change", (event) => viewer?.set_follow_cursor(event.target.checked));
	$("tg-blink").addEventListener("change", (event) => viewer?.set_auto_blink(event.target.checked));

	ui.search.addEventListener("input", filterRows);

	window.addEventListener("pointermove", (event) => {
		if (!viewer) return;
		if (event.pointerType === "touch" && event.target !== canvas) return;
		const nx = (event.clientX / window.innerWidth) * 2 - 1;
		const ny = 1 - (event.clientY / window.innerHeight) * 2;
		viewer.pointer(nx, ny, true);
	});

	canvas.addEventListener("pointermove", (event) => {
		if (viewer && drag) {
			const scale = canvas.width / canvas.getBoundingClientRect().width;
			const dx = (event.clientX - drag.x) * scale;
			const dy = (event.clientY - drag.y) * scale;
			drag.x = event.clientX;
			drag.y = event.clientY;
			if (Math.hypot(dx, dy) > 0) {
				drag.moved = true;
				viewer.pan(dx, dy);
			}
		}
	});

	canvas.addEventListener("pointerdown", (event) => {
		if (event.button !== 0) return;
		canvas.setPointerCapture(event.pointerId);
		pointers.set(event.pointerId, { x: event.clientX, y: event.clientY });
		drag = { x: event.clientX, y: event.clientY, moved: false };
		canvas.classList.add("dragging");
	});

	const endPointer = (event) => {
		pointers.delete(event.pointerId);
		drag = null;
		canvas.classList.remove("dragging");
	};
	canvas.addEventListener("pointerup", endPointer);
	canvas.addEventListener("pointercancel", endPointer);

	document.documentElement.addEventListener("pointerleave", () => viewer?.pointer(0, 0, false));

	canvas.addEventListener(
		"wheel",
		(event) => {
			event.preventDefault();
			if (!viewer) return;
			const rect = canvas.getBoundingClientRect();
			const scale = canvas.width / rect.width;
			const x = (event.clientX - rect.left) * scale;
			const y = (event.clientY - rect.top) * scale;
			viewer.zoom(Math.exp(-event.deltaY * 0.0012), x, y);
		},
		{ passive: false },
	);

	canvas.addEventListener("dblclick", () => viewer?.fit());

	let dragDepth = 0;
	window.addEventListener("dragenter", (event) => {
		event.preventDefault();
		dragDepth += 1;
		dropEl.classList.add("active");
	});
	window.addEventListener("dragover", (event) => event.preventDefault());
	window.addEventListener("dragleave", (event) => {
		event.preventDefault();
		dragDepth = Math.max(0, dragDepth - 1);
		if (dragDepth === 0) dropEl.classList.remove("active");
	});
	window.addEventListener("drop", (event) => {
		event.preventDefault();
		dragDepth = 0;
		dropEl.classList.remove("active");
		const file = event.dataTransfer?.files?.[0];
		if (file) loadFile(file);
	});
}

function filterRows() {
	const query = ui.search.value.trim().toLowerCase();
	for (const [name, entry] of rows) {
		entry.row.classList.toggle("hidden", query.length > 0 && !name.toLowerCase().includes(query));
	}
}

boot();
