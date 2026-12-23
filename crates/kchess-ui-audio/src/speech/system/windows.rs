use kchess_contracts::types::SpeechRate;
use windows::Media::SpeechSynthesis::SpeechSynthesizer;
use windows::Storage::Streams::DataReader;
use windows::core::HSTRING;

use super::{Failure, Made, Manner};

pub(super) fn synthesize(words: &str, manner: Manner) -> Result<Made, Failure> {
    let wav = spoken_wav(words, manner)?;
    crate::voice::capture::parse_wav(&wav)
        .map(|(samples, rate)| Made::Audio { samples, rate })
        .map_err(|_| Failure::Failed)
}

impl From<windows::core::Error> for Failure {
    fn from(_: windows::core::Error) -> Self {
        Failure::Failed
    }
}

fn spoken_wav(words: &str, manner: Manner) -> Result<Vec<u8>, Failure> {
    let synthesizer = SpeechSynthesizer::new()?;
    choose_voice(&synthesizer, manner.language.tag())?;
    synthesizer.Options()?.SetSpeakingRate(match manner.rate {
        SpeechRate::Slow => 0.75,
        SpeechRate::Normal => 1.,
        SpeechRate::Fast => 1.4,
    })?;
    let stream = synthesizer
        .SynthesizeTextToStreamAsync(&HSTRING::from(words))?
        .join()?;
    let size = u32::try_from(stream.Size()?).map_err(|_| Failure::Failed)?;
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
    reader.LoadAsync(size)?.join()?;
    let mut wav = vec![0; size as usize];
    reader.ReadBytes(&mut wav)?;
    Ok(wav)
}

fn choose_voice(synthesizer: &SpeechSynthesizer, tag: &str) -> Result<(), Failure> {
    let wanted = tag.split('-').next().unwrap_or(tag);
    let speaks = |language: &HSTRING| {
        language
            .to_string()
            .split('-')
            .next()
            .is_some_and(|spoken| spoken.eq_ignore_ascii_case(wanted))
    };
    if let Ok(default) = SpeechSynthesizer::DefaultVoice()
        && speaks(&default.Language()?)
    {
        return Ok(());
    }
    for voice in SpeechSynthesizer::AllVoices()? {
        if speaks(&voice.Language()?) {
            synthesizer.SetVoice(&voice)?;
            return Ok(());
        }
    }
    Err(Failure::NoVoice)
}
