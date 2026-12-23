use kchess_contracts::types::SpeechRate;
use kchess_contracts::voice::Speech;
use windows::Media::SpeechSynthesis::SpeechSynthesizer;
use windows::Storage::Streams::DataReader;
use windows::core::HSTRING;

use super::Manner;

enum Failure {
    NoVoice,
    Failed,
}

pub(super) async fn speak(words: &str, manner: Manner) -> Speech {
    let words = words.to_string();
    match tokio::task::spawn_blocking(move || spoken_wav(&words, manner)).await {
        Ok(Ok(wav)) => super::recorded(&wav),
        Ok(Err(Failure::NoVoice)) => Speech::NoVoice,
        Ok(Err(Failure::Failed)) | Err(_) => Speech::Failed,
    }
}

impl From<windows::core::Error> for Failure {
    fn from(_: windows::core::Error) -> Self {
        Failure::Failed
    }
}

fn spoken_wav(words: &str, manner: Manner) -> Result<Vec<u8>, Failure> {
    let synthesizer = SpeechSynthesizer::new()?;
    choose_voice(&synthesizer, manner.language.as_str())?;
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
    let speaks = |language: &HSTRING| {
        language
            .to_string()
            .split('-')
            .next()
            .is_some_and(|spoken| spoken.eq_ignore_ascii_case(tag))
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
