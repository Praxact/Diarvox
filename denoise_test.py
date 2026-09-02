import soundfile as sf
import numpy as np
from scipy import signal
import sys

def simple_denoise(in_path, out_path, noise_secs=0.3, thresh_factor=1.5):
    data, sr = sf.read(in_path)
    if data.ndim > 1:
        data = data.mean(axis=1)
    # STFT
    f, t, Zxx = signal.stft(data, fs=sr, nperseg=1024, noverlap=768, window='hann')
    mag = np.abs(Zxx)
    phase = np.angle(Zxx)
    # Estimate noise from first noise_secs
    n_frames = int(noise_secs / (t[1]-t[0]) if len(t)>1 else 10)
    n_frames = min(n_frames, Zxx.shape[1]//4)
    if n_frames < 1:
        n_frames = 1
    noise_mag = np.median(mag[:, :n_frames], axis=1, keepdims=True)
    # Spectral gating
    thresh = noise_mag * thresh_factor
    mask = mag > thresh
    # Apply mask, keep phase
    mag_denoised = mag * mask
    Zxx_denoised = mag_denoised * np.exp(1j * phase)
    _, data_denoised = signal.istft(Zxx_denoised, fs=sr, nperseg=1024, noverlap=768, window='hann', input_onesided=True)
    # Trim/pad to original length
    if len(data_denoised) > len(data):
        data_denoised = data_denoised[:len(data)]
    elif len(data_denoised) < len(data):
        data_denoised = np.pad(data_denoised, (0, len(data)-len(data_denoised)))
    # Normalize slightly
    max_val = np.max(np.abs(data_denoised))
    if max_val > 0:
        data_denoised = data_denoised / max_val * 0.9
    sf.write(out_path, data_denoised, sr)
    print(f"denoised {in_path} -> {out_path} (sr {sr}, {len(data)/sr:.2f}s)")

if __name__ == "__main__":
    for name in ["src/test/sample2.wav", "src/test/trouble_sharpen.wav", "src/test/sample3.wav"]:
        try:
            simple_denoise(name, name.replace(".wav", "_denoised.wav"))
        except Exception as e:
            print(f"fail {name}: {e}", file=sys.stderr)
