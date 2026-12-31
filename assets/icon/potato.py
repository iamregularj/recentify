# Recentify 아이콘의 회오리감자. 감자 하나를 나선으로 깎아 꼬치를 따라 늘인 모양을 만들어 투명 바탕으로 렌더링한다.
# 사용: blender -b -P potato.py -- <출력 png> <한 변 px> <샘플 수> <바퀴 수> <보는 높이(도)> <그림체>
# 아이콘에 쓰는 그림체는 둘이다. toon: 납작한 노랑·주황에 갈색 외곽선(앱 아이콘). mono: 윗면만 검정, 틈은 투명(메뉴 막대).
# 나머지 그림체(clean, flat, glyph, clay, line)는 시안을 비교할 때 쓴 것이다.
import bpy, bmesh, math, sys
from mathutils import Vector

argv = sys.argv[sys.argv.index("--") + 1:]
OUT, SIZE, SAMPLES = argv[0], int(argv[1]), int(argv[2])
TURNS = float(argv[3]) if len(argv) > 3 else 6.0
ELEV = float(argv[4]) if len(argv) > 4 else 22.0
STYLE = argv[5] if len(argv) > 5 else "clean"      # clean | toon | flat | glyph | clay | line
bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene

def lin(hexs):
    h = hexs.lstrip("#"); out = []
    for k in (0, 2, 4):
        c = int(h[k:k + 2], 16) / 255
        out.append(c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4)
    return (*out, 1.0)
def smooth(x):
    x = max(0.0, min(1.0, x)); return x * x * (3 - 2 * x)

H, RMAX, STICK_R = 5.0, 1.22, 0.11
THICK = 0.11
if STYLE == 'clay': RMAX, STICK_R, THICK = 1.30, 0.14, 0.20
if STYLE == 'mono': RMAX, STICK_R, THICK = 2.10, 0.24, 0.30      # 메뉴 막대 크기에서 눈에 띄도록 넓고 굵게
SEG, RAD = 112, 10
LOBES = 9            # 한 바퀴에 가장자리 물결 수(감자칩의 주름을 가지런히 정리한 것)

def radius(u):
    return RMAX * (0.50 + 0.50 * math.sin(math.pi * (u ** 0.8)) ** 0.9)

n_theta = int(TURNS * SEG)
bm = bmesh.new(); grid = []; rim = []
for i in range(n_theta + 1):
    th = 2 * math.pi * i / SEG; u = i / n_theta
    # 양 끝은 띠가 꼬치에서 자라나듯 반 바퀴에 걸쳐 넓어진다(끝에 조각이 덜렁 남지 않게).
    grow = smooth(u * TURNS / 0.6) * smooth((1 - u) * TURNS / 0.6)
    R = STICK_R + (radius(u) - STICK_R) * grow
    R *= 1 + 0.03 * math.sin(LOBES * th)
    row = []
    for j in range(RAD + 1):
        s = j / RAD
        r = STICK_R * 0.8 + (R - STICK_R * 0.8) * s
        z = u * H - 0.10 * (s ** 2) * R + 0.022 * math.sin(LOBES * th + 1.2) * s ** 2
        row.append(bm.verts.new((r * math.cos(th), -r * math.sin(th), z))); rim.append(s)
    grid.append(row)
for i in range(n_theta):
    for j in range(RAD):
        bm.faces.new((grid[i][j], grid[i + 1][j], grid[i + 1][j + 1], grid[i][j + 1]))
bm.normal_update()
mesh = bpy.data.meshes.new("potato"); bm.to_mesh(mesh); bm.free()
attr = mesh.color_attributes.new("rim", 'FLOAT_COLOR', 'POINT')
for idx, s in enumerate(rim):
    attr.data[idx].color = (s, s, s, 1.0)
for p in mesh.polygons: p.use_smooth = True
potato = bpy.data.objects.new("potato", mesh); scene.collection.objects.link(potato)
sol = potato.modifiers.new("solid", 'SOLIDIFY'); sol.thickness = THICK; sol.offset = 0
sub = potato.modifiers.new("subd", 'SUBSURF'); sub.levels = 1; sub.render_levels = 2 if STYLE in ('clean', 'clay') else 1

def new_mat(name):
    m = bpy.data.materials.new(name); m.use_nodes = True
    return m, m.node_tree, m.node_tree.nodes["Principled BSDF"]

def flat_potato(top, edge, under):
    # 빛을 받지 않는 납작한 색: 윗면, 가장자리 띠, 아랫면 세 가지.
    m = bpy.data.materials.new("potato"); m.use_nodes = True; nt = m.node_tree; N, L = nt.nodes, nt.links
    N.remove(N["Principled BSDF"])
    a = N.new("ShaderNodeAttribute"); a.attribute_name = "rim"
    gt = N.new("ShaderNodeMath"); gt.operation = 'GREATER_THAN'; gt.inputs[1].default_value = 0.88
    L.new(a.outputs["Fac"], gt.inputs[0])
    geo = N.new("ShaderNodeNewGeometry"); sep = N.new("ShaderNodeSeparateXYZ"); L.new(geo.outputs["Normal"], sep.inputs[0])
    dn = N.new("ShaderNodeMath"); dn.operation = 'LESS_THAN'; dn.inputs[1].default_value = -0.15
    L.new(sep.outputs["Z"], dn.inputs[0])
    def mix(fac, ca, cb):
        mx = N.new("ShaderNodeMix"); mx.data_type = 'RGBA'
        ins = {i.identifier: i for i in mx.inputs}; L.new(fac, ins["Factor_Float"])
        for key, c in (("A_Color", ca), ("B_Color", cb)):
            if isinstance(c, str): ins[key].default_value = lin(c)
            else: L.new(c, ins[key])
        return next(o for o in mx.outputs if o.identifier == "Result_Color")
    c1 = mix(dn.outputs[0], top, under)
    c2 = mix(gt.outputs[0], c1, edge)
    em = N.new("ShaderNodeEmission"); L.new(c2, em.inputs["Color"])
    L.new(em.outputs[0], N["Material Output"].inputs["Surface"])
    return m
def flat_color(name, color):
    m = bpy.data.materials.new(name); m.use_nodes = True; nt = m.node_tree
    nt.nodes.remove(nt.nodes["Principled BSDF"])
    em = nt.nodes.new("ShaderNodeEmission"); em.inputs["Color"].default_value = lin(color)
    nt.links.new(em.outputs[0], nt.nodes["Material Output"].inputs["Surface"]); return m
def holdout(name):
    m = bpy.data.materials.new(name); m.use_nodes = True; nt = m.node_tree
    nt.nodes.remove(nt.nodes["Principled BSDF"])
    h = nt.nodes.new("ShaderNodeHoldout"); nt.links.new(h.outputs[0], nt.nodes["Material Output"].inputs["Surface"]); return m

def mono_potato():
    # 윗면만 검정으로 남기고 가장자리 띠와 아랫면은 뚫는다: 뚫린 틈이 나선의 결이 된다.
    m = bpy.data.materials.new("potato"); m.use_nodes = True; nt = m.node_tree; N, L = nt.nodes, nt.links
    N.remove(N["Principled BSDF"])
    a = N.new("ShaderNodeAttribute"); a.attribute_name = "rim"
    lt = N.new("ShaderNodeMath"); lt.operation = 'LESS_THAN'; lt.inputs[1].default_value = 0.86
    L.new(a.outputs["Fac"], lt.inputs[0])
    geo = N.new("ShaderNodeNewGeometry"); sep = N.new("ShaderNodeSeparateXYZ"); L.new(geo.outputs["Normal"], sep.inputs[0])
    up = N.new("ShaderNodeMath"); up.operation = 'GREATER_THAN'; up.inputs[1].default_value = -0.15
    L.new(sep.outputs["Z"], up.inputs[0])
    both = N.new("ShaderNodeMath"); both.operation = 'MULTIPLY'
    L.new(lt.outputs[0], both.inputs[0]); L.new(up.outputs[0], both.inputs[1])
    em = N.new("ShaderNodeEmission"); em.inputs["Color"].default_value = (0, 0, 0, 1)
    ho = N.new("ShaderNodeHoldout"); mx = N.new("ShaderNodeMixShader")
    L.new(both.outputs[0], mx.inputs[0]); L.new(ho.outputs[0], mx.inputs[1]); L.new(em.outputs[0], mx.inputs[2])
    L.new(mx.outputs[0], N["Material Output"].inputs["Surface"])
    return m

if STYLE == "mono":
    m = mono_potato()
elif STYLE in ("toon", "flat"):
    m = flat_potato("#FFD23F", "#F28C1E", "#E67A12")
elif STYLE == "glyph":
    m = flat_potato("#FFFFFF", "#FFD7A6", "#FFC27A")
elif STYLE == "line":
    m = holdout("potato")
else:
    m, nt, b = new_mat("potato"); N, L = nt.nodes, nt.links
    a = N.new("ShaderNodeAttribute"); a.attribute_name = "rim"
    ramp = N.new("ShaderNodeValToRGB"); e = ramp.color_ramp.elements
    if STYLE == "clay":
        e[0].position = 0.0; e[0].color = lin("#FFDD7A"); e[1].position = 1.0; e[1].color = lin("#FFB95A")
        b.inputs["Roughness"].default_value = 0.95
    else:
        e[0].position = 0.0; e[0].color = lin("#FFD84D"); e[1].position = 1.0; e[1].color = lin("#F2861B")
        k = e.new(0.80); k.color = lin("#FFCB3A"); k = e.new(0.95); k.color = lin("#F9A024")
        b.inputs["Roughness"].default_value = 0.4
        if "Coat Weight" in b.inputs: b.inputs["Coat Weight"].default_value = 0.15
    L.new(a.outputs["Fac"], ramp.inputs[0]); L.new(ramp.outputs["Color"], b.inputs["Base Color"])
potato.data.materials.append(m)

# 꼬치: 위로 갈수록 살짝 가늘고 끝이 둥글게 뾰족하다. 색은 밝은 나무색 하나.
Z0, Z1 = (-1.25, H + 0.95) if STYLE != 'mono' else (-0.85, H + 0.6)
bm = bmesh.new(); rings = []; NR, NV = 48, 24
for i in range(NR + 1):
    t = i / NR; z = Z0 + (Z1 - Z0) * t
    r = STICK_R * (1.0 - 0.12 * t)
    tip = (1 - t) / 0.10
    if tip < 1: r *= max(0.02, math.sin(tip * math.pi / 2) ** 0.7)
    if t < 0.02: r *= 0.75 + 0.25 * (t / 0.02)             # 아래 끝은 살짝 둥글린다
    rings.append([bm.verts.new((r * math.cos(2 * math.pi * k / NV), r * math.sin(2 * math.pi * k / NV), z)) for k in range(NV)])
for i in range(NR):
    for k in range(NV):
        bm.faces.new((rings[i][k], rings[i][(k + 1) % NV], rings[i + 1][(k + 1) % NV], rings[i + 1][k]))
bm.faces.new(list(reversed(rings[0]))); bm.faces.new(rings[-1]); bm.normal_update()
smesh = bpy.data.meshes.new("stick"); bm.to_mesh(smesh); bm.free()
for p in smesh.polygons: p.use_smooth = True
stick = bpy.data.objects.new("stick", smesh); scene.collection.objects.link(stick)
if STYLE in ("toon", "flat"): m = flat_color("wood", "#EBCB96")
elif STYLE == "glyph": m = flat_color("wood", "#FFE6C4")
elif STYLE == "mono": m = flat_color("wood", "#000000")
elif STYLE == "line": m = holdout("wood")
else:
    m, nt, b = new_mat("wood")
    b.inputs["Base Color"].default_value = lin("#F0D3A4" if STYLE == "clay" else "#E9C48C")
    b.inputs["Roughness"].default_value = 0.95 if STYLE == "clay" else 0.6
stick.data.materials.append(m)

pivot = Vector((0, 0, H / 2 - 0.15))
root = bpy.data.objects.new("root", None); scene.collection.objects.link(root); root.location = pivot
for o in (potato, stick):
    o.parent = root; o.location = -pivot
root.rotation_euler = (0, math.radians(15), 0)

cam_d = bpy.data.cameras.new("cam"); cam_d.type = 'ORTHO'; cam_d.ortho_scale = 7.5 if STYLE != 'mono' else 6.5
cam = bpy.data.objects.new("cam", cam_d); scene.collection.objects.link(cam); scene.camera = cam
elev = math.radians(ELEV)
cam.location = pivot + Vector((0, -math.cos(elev), math.sin(elev))) * 14
cam.rotation_euler = (pivot - cam.location).to_track_quat('-Z', 'Y').to_euler()

def area(name, loc, power, size, color=(1, 1, 1)):
    d = bpy.data.lights.new(name, 'AREA'); d.energy = power; d.size = size; d.color = color
    o = bpy.data.objects.new(name, d); scene.collection.objects.link(o)
    o.location = loc; o.rotation_euler = (pivot - Vector(loc)).to_track_quat('-Z', 'Y').to_euler()
area("key", (-3.5, -7.0, 9.0), 900, 7.0, (1.0, 0.98, 0.94))       # 넓고 부드러운 빛: 그림자가 딱딱하지 않게
area("fill", (6.5, -6.0, 3.5), 520, 8.0)
area("top", (0.0, 1.0, 11.0), 300, 6.0)
world = bpy.data.worlds.new("w"); scene.world = world; world.use_nodes = True
bg = world.node_tree.nodes["Background"]; bg.inputs[0].default_value = (1, 0.97, 0.92, 1); bg.inputs[1].default_value = 0.55

scene.render.engine = 'CYCLES'; scene.cycles.samples = SAMPLES; scene.cycles.use_denoising = True
scene.render.film_transparent = True
scene.render.resolution_x = scene.render.resolution_y = SIZE; scene.render.resolution_percentage = 100
scene.render.image_settings.file_format = 'PNG'; scene.render.image_settings.color_mode = 'RGBA'
scene.view_settings.view_transform = 'Standard'
if STYLE in ("toon", "line"):
    scene.render.use_freestyle = True
    scene.render.line_thickness_mode = 'ABSOLUTE'
    vl = bpy.context.view_layer
    fs = vl.freestyle_settings
    ls = fs.linesets[0] if len(fs.linesets) else fs.linesets.new("lines")
    ls.select_silhouette = True; ls.select_border = True; ls.select_crease = False; ls.select_contour = True
    if ls.linestyle is None: ls.linestyle = bpy.data.linestyles.new("line")
    st = ls.linestyle
    st.thickness = SIZE / 1024 * (5.0 if STYLE == "toon" else 9.0)
    st.color = lin("#6A3A10")[:3] if STYLE == "toon" else (1, 1, 1)
scene.render.filepath = OUT
bpy.ops.render.render(write_still=True)
