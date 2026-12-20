#!/usr/bin/env python3
"""Cuts the demo video from a recording of web/tests/demo-live.sh.

   demo-edit.py REC_DIR OUT.mp4 [--tts PIPER_BIN --voice MODEL.onnx] [--max 175] [--no-titles]

Each caption of the timeline starts a slot; its narration (Piper, offline) sets the slot's length. Inside a slot the
waits for a Zcash block are squeezed to a short piece with a "real time" badge, the rest plays sped up to fit. The
whole video stays under --max seconds. Nothing is staged: every frame is the recorded screen.
"""
import json
import os
import re
import subprocess
import sys

args = sys.argv[1:]
REC, OUT = args[0], args[1]
opt = lambda k, d=None: args[args.index(k) + 1] if k in args else d
PIPER, VOICE, MAX = opt('--tts'), opt('--voice'), float(opt('--max', '175'))
FONT = opt('--font', '/usr/share/fonts/truetype/lato/Lato-Semibold.ttf')
FONT_B = opt('--font-bold', '/usr/share/fonts/truetype/lato/Lato-Bold.ttf')
WAIT_OUT = 2.2          # a block wait on screen, seconds
MIN_SLOT, MAX_SLOT = 3.5, 16.0

tl = json.load(open(os.path.join(REC, 'timeline.json')))
rec0 = int(open(os.path.join(REC, 'rec-start.ms')).read().strip())
ev = [dict(e, s=(e['t'] - rec0) / 1000.0) for e in tl['tl']]
start = next(e['s'] for e in ev if e.get('start'))
end = next((e['s'] for e in ev if e.get('end')), ev[-1]['s'] + 3)
caps = [e for e in ev if 'cap' in e]
if '--no-titles' in args:   # the opening and closing title cards come from a separate intro / outro
    caps = [c for c in caps if not c['cap'].startswith('ZBOND \u00b7')]
    start = caps[0]['s']
    end = next((e['s'] for e in ev if 'cap' in e and e['s'] > caps[-1]['s']), end)
waits = []
for i, e in enumerate(ev):
    if 'wait' in e:
        stop = next((x['s'] for x in ev[i + 1:] if x.get('waitEnd')), end)
        waits.append((e['s'], stop, e['wait']))


def spoken(t):
    t = t.replace('zbond.cc', 'zbond dot cc').replace('2-of-3', 'two of three').replace(' · ', ', ').replace('ZBOND', 'Z bond')
    t = re.sub(r'@(\w+)', r'\1', t)
    t = t.replace('(left)', 'on the left').replace('(right)', 'on the right').replace('\u2019', "'")
    return t


def dur(f):
    return float(subprocess.check_output(['ffprobe', '-v', 'error', '-show_entries', 'format=duration', '-of', 'csv=p=0', f]).decode())


os.makedirs(os.path.join(REC, 'voice'), exist_ok=True)
slots = []
for i, c in enumerate(caps):
    a = max(c['s'], start)
    b = caps[i + 1]['s'] if i + 1 < len(caps) else end
    wav, vlen = None, 0.0
    if PIPER:
        wav = os.path.join(REC, 'voice', f'{i:02d}.wav')
        subprocess.run([PIPER, '-m', VOICE, '-f', wav, '--length-scale', '0.95'], input=spoken(c['cap']).encode(), check=True, capture_output=True)
        vlen = dur(wav)
    # pieces: plain stretches and block waits inside [a, b)
    pieces, t = [], a
    for (wa, wb, what) in waits:
        if wb <= a or wa >= b:
            continue
        wa, wb = max(wa, a), min(wb, b)
        if wa > t:
            pieces.append(['play', t, wa])
        pieces.append(['wait', wa, wb, what])
        t = wb
    if t < b:
        pieces.append(['play', t, b])
    pieces = [p for p in pieces if p[2] - p[1] > 0.05]
    nwait = sum(1 for p in pieces if p[0] == 'wait')
    play_real = sum(p[2] - p[1] for p in pieces if p[0] == 'play')
    want = min(max(vlen + 0.9, MIN_SLOT, nwait * WAIT_OUT + 1.5), max(MAX_SLOT, vlen + 0.9))
    want = max(want, min(play_real, 6.0) + nwait * WAIT_OUT)   # never faster than needed when the slot is short
    slots.append(dict(cap=c['cap'], wav=wav, vlen=vlen, pieces=pieces, want=want, nwait=nwait, play_real=play_real))

total = sum(s['want'] for s in slots)
if total > MAX:   # squeeze the slots that are longer than their narration
    extra = total - MAX
    slack = [max(0.0, s['want'] - max(s['vlen'] + 0.6, s['nwait'] * WAIT_OUT + 1.0)) for s in slots]
    k = min(1.0, extra / max(sum(slack), 1e-6))
    for s, sl in zip(slots, slack):
        s['want'] -= sl * k
print(f'{len(slots)} slots, {sum(s["want"] for s in slots):.1f} s')

# filter graph: every piece trimmed and retimed, concatenated; captions and badges drawn on the output timeline
fc, labels, draws, audio, t_out = [], [], [], [], 0.0


def esc(s):
    return s.replace('\\', '\\\\').replace("'", '\u2019').replace(':', '\\:').replace('%', '\\%').replace(',', '\\,')


n = 0
for si, s in enumerate(slots):
    play_out = max(0.3, s['want'] - s['nwait'] * WAIT_OUT)
    speed = max(1.0, s['play_real'] / play_out) if s['play_real'] > 0 else 1.0
    s_t0 = t_out
    for p in s['pieces']:
        a, b = p[1], p[2]
        if p[0] == 'wait':
            d_out, sp = WAIT_OUT, (b - a) / WAIT_OUT
            draws.append((t_out, t_out + d_out, f'\u23e9  {p[3]}  \u00b7  {round(b - a)} s in real time', 'badge'))
        else:
            sp = speed
            d_out = (b - a) / sp
        fc.append(f'[0:v]trim=start={a:.3f}:end={b:.3f},setpts=(PTS-STARTPTS)/{sp:.5f},fps=30[v{n}]')
        labels.append(f'[v{n}]')
        n += 1
        t_out += d_out
    # a slot shorter than its narration holds its last frame
    if t_out - s_t0 < s['want'] - 0.05:
        hold = s['want'] - (t_out - s_t0)
        last = labels.pop()
        fc.append(f'{last}tpad=stop_mode=clone:stop_duration={hold:.3f}[v{n}]')
        labels.append(f'[v{n}]')
        n += 1
        t_out += hold
    draws.append((s_t0, t_out, s['cap'], 'title' if si in (0, len(slots) - 1) else 'cap'))
    if s['wav']:
        audio.append((s_t0 + 0.25, s['wav']))

fc.append(''.join(labels) + f'concat=n={len(labels)}:v=1:a=0[cat]')
chain = '[cat]scale=1920:1080:flags=lanczos'
for (a, b, text, kind) in draws:
    en = f"enable='between(t\\,{a:.3f}\\,{b:.3f})'"
    if kind == 'badge':
        chain += (f",drawtext=fontfile={FONT}:text='{esc(text)}':fontsize=30:fontcolor=white:box=1:boxcolor=0x000000@0.72"
                  f":boxborderw=18:x=(w-tw)/2:y=150:{en}")
    elif kind == 'title':
        chain += (f",drawtext=fontfile={FONT_B}:text='{esc(text)}':fontsize=46:fontcolor=white:box=1:boxcolor=0x0a0a0a@0.86"
                  f":boxborderw=30:x=(w-tw)/2:y=h-200:{en}")
    else:
        chain += (f",drawtext=fontfile={FONT}:text='{esc(text)}':fontsize=38:fontcolor=white:box=1:boxcolor=0x0a0a0a@0.84"
                  f":boxborderw=24:x=(w-tw)/2:y=h-170:{en}")
chain += f',fade=t=in:st=0:d=0.6,fade=t=out:st={t_out - 0.8:.3f}:d=0.8[vout]'
fc.append(chain)
inputs = ['-i', os.path.join(REC, 'screen.mkv')]
for i, (at, wav) in enumerate(audio):
    inputs += ['-i', wav]
    fc.append(f'[{i + 1}:a]adelay={int(at * 1000)}|{int(at * 1000)},apad[a{i}]')
if audio:
    fc.append(''.join(f'[a{i}]' for i in range(len(audio))) + f'amix=inputs={len(audio)}:normalize=0,atrim=0:{t_out:.3f},volume=1.6[aout]')
graph = os.path.join(REC, 'graph.txt')
open(graph, 'w').write(';\n'.join(fc))
cmd = ['ffmpeg', '-hide_banner', '-loglevel', 'error', '-y'] + inputs + ['-filter_complex_script', graph, '-map', '[vout]']
if audio:
    cmd += ['-map', '[aout]', '-c:a', 'aac', '-b:a', '160k']
cmd += ['-c:v', 'libx264', '-preset', 'medium', '-crf', '20', '-pix_fmt', 'yuv420p', '-movflags', '+faststart', '-t', f'{t_out:.3f}', OUT]
subprocess.run(cmd, check=True)
print(f'{OUT}: {dur(OUT):.1f} s')
