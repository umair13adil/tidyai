/** Music for memory videos: the tunes that ship with TidyAI, and the user's own files. */
import bigAdventure from "../assets/music/big-adventure.mp3";
import goldenDays from "../assets/music/golden-days.mp3";
import goodTimes from "../assets/music/good-times.mp3";
import lateEvening from "../assets/music/late-evening.mp3";
import openRoad from "../assets/music/open-road.mp3";
import sundayWaltz from "../assets/music/sunday-waltz.mp3";

export const tracks = {
  "golden-days": { label: "Golden days", detail: "Soft piano and strings", url: goldenDays },
  "open-road": { label: "Open road", detail: "Easy guitar, for trips", url: openRoad },
  "good-times": { label: "Good times", detail: "Happy, with claps", url: goodTimes },
  "sunday-waltz": { label: "Sunday waltz", detail: "Old-time accordion", url: sundayWaltz },
  "late-evening": { label: "Late evening", detail: "Calm keys and a slow beat", url: lateEvening },
  "big-adventure": { label: "Big adventure", detail: "Strings and horns that grow", url: bigAdventure },
} as const;
export type TrackId = keyof typeof tracks;

/** Reads sound without opening the speakers. */
export const decode = (bytes: ArrayBuffer): Promise<AudioBuffer> => new OfflineAudioContext(2, 1, 48000).decodeAudioData(bytes);

export async function loadTrack(id: TrackId): Promise<AudioBuffer> {
  return decode(await (await fetch(tracks[id].url)).arrayBuffer());
}

/** Plays the part of a song that belongs to the rest of a video, with the same soft
 * end as in the file. Returns how to stop it. */
export function play(sound: AudioBuffer, at: number, end: number): () => void {
  const context = new AudioContext();
  const source = context.createBufferSource();
  source.buffer = sound;
  source.loop = true;
  const volume = context.createGain();
  connectWithFade(context, source, volume, end - at);
  source.start(0, at % sound.duration);
  source.stop(context.currentTime + end - at);
  return () => void context.close();
}

/** Seconds of the soft end. */
const FADE = 2;

/** Fades out in the last seconds of `left`. */
export function connectWithFade(context: BaseAudioContext, source: AudioNode, volume: GainNode, left: number) {
  const now = context.currentTime;
  volume.gain.setValueAtTime(Math.min(1, left / FADE), now);
  if (left > FADE) volume.gain.setValueAtTime(1, now + left - FADE);
  volume.gain.linearRampToValueAtTime(0, now + left);
  source.connect(volume).connect(context.destination);
}
