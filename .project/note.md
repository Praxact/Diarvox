https://livekit.com/products/agents-ui

done - npx shadcn@latest add @livekit/agents-ui-agent-audio-visualizer-wave

npx shadcn@latest add @livekit/agents-ui-agent-audio-visualizer-bar




--
whisper-base (Multilingual)
qwen2.5:0.5b

--
- If you want the first dictation fast too: a startup pre-warm (one silent whisper-cli call at daemon launch) would absorb the 6.12s shader warm-up so every real dictation is ~4s. It costs 4s at app start and 500MB transient RAM. I'd only bother if the first-use sluggishness actually bothers you.
- If latency matters more than it does now: whisper-server (keeps the model hot) would cut the ~480ms load + part of the spawn overhead — but that's a real architecture change, and I wouldn't do it speculatively when 4s is within your 2-4s target.


===
1. Bigger model — small is the usual sweet spot for accuracy/speed. medium if you have the VRAM.
3. Initial prompt — give whisper a hint about the domain.
4. Audio hygiene — mic gain, distance, VAD silence trim. base is very sensitive to low volume.
5. Bring back light LLM polish — would fix grammar like How you sharp -> How do you sharpen but adds latency.