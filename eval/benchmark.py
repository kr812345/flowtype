#!/usr/bin/env python3
"""Held-out English and Hindi-English recognition benchmark.

This script records measurements. It does not decide that a model is good
enough for release, and it does not compare against Wispr Flow.
"""
import argparse, json, os, random, subprocess, sys, tarfile, time, wave
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DATA = ROOT / "eval" / "data"
RESULTS = ROOT / "eval" / "results"

def normalize(text):
    out = []
    for ch in text.lower():
        if ch.isalnum() or '\u0900' <= ch <= '\u097f' or ch == "'":
            out.append(ch)
        elif out and out[-1] != " ":
            out.append(" ")
    return "".join(out).strip()

def wer(reference, hypothesis):
    ref, hyp = normalize(reference).split(), normalize(hypothesis).split()
    if not ref:
        return 0.0 if not hyp else 1.0, len(hyp)
    rows = range(len(hyp) + 1)
    for i, left in enumerate(ref, 1):
        nxt = [i]
        for j, right in enumerate(hyp, 1):
            nxt.append(min(rows[j] + 1, nxt[j - 1] + 1, rows[j - 1] + (left != right)))
        rows = nxt
    return rows[-1] / len(ref), rows[-1]

def select_librispeech(limit):
    rows = []
    for transcript in (DATA / "LibriSpeech" / "test-clean").glob("*/*/*.trans.txt"):
        for line in transcript.read_text(encoding="utf-8").splitlines():
            utt, _, text = line.partition(" ")
            audio = transcript.with_name(utt + ".flac")
            if audio.is_file():
                rows.append((utt, audio, text, utt.split("-")[0]))
    speakers = {}
    for row in rows:
        speakers.setdefault(row[3], []).append(row)
    pools = [speakers[key] for key in sorted(speakers)]
    chosen = []
    while len(chosen) < limit and any(pools):
        for pool in pools:
            if pool and len(chosen) < limit:
                chosen.append(pool.pop(0))
    return chosen

def select_mucs(limit):
    archive = Path("/tmp/flowtype-qa-Hindi-English_test.tar.gz")
    text, segments, scp = {}, [], {}
    with tarfile.open(archive) as tar:
        folder = DATA / "mucs"
        folder.mkdir(parents=True, exist_ok=True)
        for name in ("test/transcripts/text", "test/transcripts/segments", "test/transcripts/wav.scp"):
            member = tar.extractfile(name)
            lines = member.read().decode("utf-8").splitlines()
            if name.endswith("text"):
                for line in lines:
                    utt, _, value = line.partition(" ")
                    text[utt] = value
            elif name.endswith("segments"):
                for line in lines:
                    utt, reco, start, end = line.split()
                    segments.append((utt, reco, float(start), float(end)))
            else:
                for line in lines:
                    reco, filename = line.split()
                    scp[reco] = filename
        wanted = {scp[reco] for _, reco, _, _ in segments[:limit]}
        for member in tar.getmembers():
            if Path(member.name).name in wanted and not (folder / Path(member.name).name).exists():
                member.name = Path(member.name).name
                tar.extract(member, folder)
    return [(utt, folder / scp[reco], start, end, text[utt]) for utt, reco, start, end in segments[:limit] if utt in text]

def to_wav(source, dest, start=None, end=None):
    dest.parent.mkdir(parents=True, exist_ok=True)
    if dest.exists():
        return
    cmd = ["ffmpeg", "-y", "-loglevel", "error"]
    if start is not None:
        cmd += ["-ss", str(start), "-to", str(end)]
    cmd += ["-i", str(source), "-ac", "1", "-ar", "16000", str(dest)]
    subprocess.check_call(cmd)

def silence(dest):
    dest.parent.mkdir(parents=True, exist_ok=True)
    with wave.open(str(dest), "w") as handle:
        handle.setnchannels(1); handle.setsampwidth(2); handle.setframerate(16000)
        handle.writeframes(b"\x00\x00" * 32000)

def score_engine(name, transcribe, items):
    errors = refs = insertions = 0
    latencies = []
    samples = []
    for item in items:
        started = time.perf_counter()
        hypothesis = transcribe(item["wav"])
        elapsed = time.perf_counter() - started
        latencies.append(elapsed)
        item_wer, item_errors = wer(item["text"], hypothesis)
        ref_words = normalize(item["text"]).split()
        if ref_words:
            errors += item_errors
            refs += len(ref_words)
        else:
            insertions += len(normalize(hypothesis).split())
        samples.append({"id": item["id"], "wer": round(item_wer, 4), "seconds": round(elapsed, 3), "reference": item["text"], "hypothesis": hypothesis})
    latencies.sort()
    def pct(p):
        if not latencies: return None
        return round(latencies[min(len(latencies) - 1, int(p * (len(latencies) - 1)))], 3)
    return {"engine": name, "utterances": len(items), "wer": round(errors / refs, 4) if refs else None, "silence_insertions": insertions, "latency_s": {"p50": pct(0.5), "p95": pct(0.95)}, "samples": samples}

def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--english", type=int, default=100)
    parser.add_argument("--hinglish", type=int, default=40)
    args = parser.parse_args()
    RESULTS.mkdir(parents=True, exist_ok=True)
    english = []
    for utt, audio, text, _speaker in select_librispeech(args.english):
        wav = RESULTS / "english" / f"{utt}.wav"
        to_wav(audio, wav)
        english.append({"id": utt, "wav": wav, "text": text, "group": "librispeech-test-clean"})
    silence_wav = RESULTS / "silence.wav"
    silence(silence_wav)
    hinglish = []
    for utt, audio, start, end, text in select_mucs(args.hinglish):
        wav = RESULTS / "hinglish" / f"{utt}.wav"
        to_wav(audio, wav, start, end)
        hinglish.append({"id": utt, "wav": wav, "text": text, "group": "mucs-hindi-english-devanagari"})
    report = {"english": [], "hinglish": [], "limits": ["No Wispr Flow comparison was run.", "LibriSpeech is read English, not conversational dictation.", "MUCS Hindi-English here is Devanagari technical speech, not Romanized chat Hinglish.", "Latency is file-to-text on this machine, not Windows key-release-to-caret."]}
    binary = Path(os.environ.get("FLOWTYPE_ASR", ROOT / "target/x86_64-unknown-linux-gnu/debug/flowtype-asr"))
    env = os.environ.copy()
    env.setdefault("FLOWTYPE_VOSK_LIBRARY", "/tmp/flowtype-qa-venv/lib/python3.14/site-packages/vosk/libvosk.so")
    def recognize(model, path, hinglish=False):
        cmd = [str(binary), "recognize", "--model", str(model), "--wav", str(path)]
        if hinglish:
            cmd.append("--hinglish")
        completed = subprocess.run(cmd, env=env, text=True, capture_output=True, check=True)
        return completed.stdout.strip()
    whisper_model = ROOT / "target/speech-bench/ggml-base.bin"
    vosk_model = ROOT / "target/speech-bench/vosk-model-small-en-us-0.15"
    report["english"].append(score_engine("vosk-small-en-us-0.15", lambda path: recognize(vosk_model, path), english + [{"id": "silence", "wav": silence_wav, "text": ""}]))
    report["english"].append(score_engine("whisper-base-multilingual", lambda path: recognize(whisper_model, path), english + [{"id": "silence", "wav": silence_wav, "text": ""}]))
    report["hinglish"].append(score_engine("whisper-base-multilingual", lambda path: recognize(whisper_model, path, True), hinglish))
    report["binary"] = str(binary)
    destination = RESULTS / "benchmark.json"
    destination.write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
    print(destination)

if __name__ == "__main__":
    main()
