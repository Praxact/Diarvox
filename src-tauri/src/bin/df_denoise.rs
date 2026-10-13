use anyhow::Result;
use deep_filter::tract::{DfParams, DfTract, RuntimeParams};
use deep_filter::transforms::resample;
use deep_filter::wav_utils::{write_wav_arr2, ReadWav};
use ndarray::{Array2, Axis};

fn denoise_file(input: &str, output: &str) -> Result<()> {
    // Half strength: limit attenuation to 20dB and mix 50% noisy + 50% enhanced
    // so the model doesn't over-suppress and turn speech into [BLANK_AUDIO].
    let r_params = RuntimeParams::default().with_atten_lim(20.0);
    let df_params = DfParams::default();
    let mut model = DfTract::new(df_params, &r_params)?;
    let sr = model.sr;
    let reader = ReadWav::new(input)?;
    let sample_sr = reader.sr;
    let mut noisy = reader.samples_arr2()?;
    println!(
        "Input: {} ({} Hz, {} samples, {} ch)",
        input,
        sample_sr,
        noisy.len_of(Axis(1)),
        noisy.len_of(Axis(0))
    );
    if sr != sample_sr {
        noisy = resample(noisy.view(), sample_sr, sr, None).expect("resample");
    }
    let noisy = noisy.as_standard_layout();
    let mut enh: Array2<f32> = ndarray::ArrayD::default(noisy.shape()).into_dimensionality()?;
    for (ns_f, enh_f) in noisy
        .view()
        .axis_chunks_iter(Axis(1), model.hop_size)
        .zip(enh.view_mut().axis_chunks_iter_mut(Axis(1), model.hop_size))
    {
        if ns_f.len_of(Axis(1)) < model.hop_size {
            break;
        }
        model.process(ns_f, enh_f)?;
    }
    // Half strength: 50% noisy + 50% enhanced (in addition to 20dB atten limit)
    let mut enh = &enh * 0.5 + &noisy * 0.5;
    if sr != sample_sr {
        enh = resample(enh.view(), sr, sample_sr, None).expect("resample back");
    }
    write_wav_arr2(output, enh.view(), sample_sr as u32)?;
    println!("Wrote denoised: {} ({} Hz)", output, sample_sr);
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let files = if args.len() > 1 {
        args[1..].to_vec()
    } else {
        vec!["src/test/sample2.wav".into(), "src/test/sample3.wav".into()]
    };
    for f in &files {
        let out = f.replace(".wav", "_df.wav");
        println!("Denoising {} -> {}", f, out);
        denoise_file(f, &out)?;
    }
    Ok(())
}
