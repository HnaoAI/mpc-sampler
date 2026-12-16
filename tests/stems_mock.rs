//! Séparation de bout en bout sans réseau de neurones ni Internet : le modèle est remplacé
//! par une copie de l'entrée (feature `stems-mock`) et servi par un petit serveur local.
//!
//! `cargo test --no-default-features --features stems-mock --test stems_mock`
#![cfg(feature = "stems-mock")]

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::Path;
use std::sync::{Arc, Mutex};

use mpc_sampler::stems::{self, Options, Progress, StemKind};
use sha2::{Digest, Sha256};

/// Sert `/manifest.json` et `/modele.onnx` ; compte les téléchargements du modèle.
fn serve(model: Vec<u8>) -> (String, Arc<Mutex<u32>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let sha = hex(&Sha256::digest(&model));
    let manifest = format!(
        r#"{{"name":"mock","sample_rate":44100,"window":44100,"hop":22050,"stems":["vocals","drums","bass","other"],
            "artifacts":[{{"file":"modele.onnx","sha256":"{sha}","size_bytes":{},"url":"{base}/modele.onnx"}}],
            "entry":"modele.onnx"}}"#,
        model.len()
    );
    let downloads = Arc::new(Mutex::new(0));
    let count = downloads.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            loop {
                let mut h = String::new();
                if reader.read_line(&mut h).unwrap() == 0 || h == "\r\n" {
                    break;
                }
            }
            let body: &[u8] = if line.contains("/manifest.json") {
                manifest.as_bytes()
            } else {
                *count.lock().unwrap() += 1;
                &model
            };
            let mut s = stream;
            write!(
                s,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            )
            .unwrap();
            s.write_all(body).unwrap();
        }
    });
    (format!("{base}/manifest.json"), downloads)
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

fn read_stereo(path: &Path) -> (Vec<f32>, u32, u16) {
    let mut r = hound::WavReader::open(path).unwrap();
    let spec = r.spec();
    let data: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => r.samples::<f32>().map(|s| s.unwrap()).collect(),
        hound::SampleFormat::Int => r
            .samples::<i32>()
            .map(|s| s.unwrap() as f32 / (1 << (spec.bits_per_sample - 1)) as f32)
            .collect(),
    };
    (data, spec.sample_rate, spec.channels)
}

#[test]
fn separation_de_bout_en_bout() {
    let root = std::env::temp_dir().join(format!("mpc-stems-mock-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    // Cache du modèle isolé, et pas de proxy pour le serveur local.
    std::env::set_var("XDG_CACHE_HOME", root.join("cache"));
    std::env::set_var("HOME", &root);
    std::env::set_var("NO_PROXY", "127.0.0.1");
    std::env::set_var("no_proxy", "127.0.0.1");

    let (manifest_url, downloads) = serve(b"faux modele".to_vec());
    let options = Options {
        manifest_url: Some(manifest_url),
    };

    // 3 s de mono 48 kHz : la séparation doit le passer en stéréo 44,1 kHz.
    let sr = 48_000;
    let mono: Vec<f32> = (0..sr * 3)
        .map(|i| 0.5 * (i as f32 * 440.0 * std::f32::consts::TAU / sr as f32).sin())
        .collect();
    let input = root.join("Ma boucle.wav");
    mpc_sampler::sample::write_wav_mono(&input, &mono, sr as u32).unwrap();

    assert!(!stems::model_is_cached());
    let events = Arc::new(Mutex::new(Vec::new()));
    let ev = events.clone();
    let sep =
        stems::separate(&input, &root, &options, move |p| ev.lock().unwrap().push(p)).unwrap();

    assert_eq!(*downloads.lock().unwrap(), 1);
    assert!(stems::model_is_cached());
    assert_eq!(sep.dossier, root.join("Ma boucle - stems"));
    assert!((sep.duree_morceau.as_secs_f64() - 3.0).abs() < 0.01);
    let names: Vec<_> = sep
        .stems
        .iter()
        .map(|(_, p)| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        names,
        [
            "Ma boucle - voix.wav",
            "Ma boucle - batterie.wav",
            "Ma boucle - basse.wav",
            "Ma boucle - autres.wav"
        ]
    );
    // Le dossier de travail est effacé.
    let entries: Vec<_> = std::fs::read_dir(&sep.dossier).unwrap().flatten().collect();
    assert_eq!(entries.len(), 4);

    for (_, path) in &sep.stems {
        let (data, rate, channels) = read_stereo(path);
        assert_eq!((rate, channels), (44_100, 2));
        let frames = data.len() / 2;
        assert!((frames as i64 - 3 * 44_100).abs() < 10, "{frames} trames");
        // Le faux modèle recopie l'entrée : même niveau (~0,35 pour un sinus de 0,5).
        let level = rms(&data);
        assert!((level - 0.3536).abs() < 0.02, "niveau {level}");
    }

    let ev = events.lock().unwrap();
    assert!(matches!(ev.first(), Some(Progress::Telechargement { .. })));
    assert!(ev
        .iter()
        .any(|p| matches!(p, Progress::Analyse(x) if *x >= 1.0)));
    assert_eq!(ev.last(), Some(&Progress::Termine));
    drop(ev);

    // Les stems se chargent comme samples de pads, nommés en français.
    let samples = sep.load_samples(40_000, None).unwrap();
    assert_eq!(samples.len(), 4);
    assert_eq!(samples[1].0, StemKind::Batterie);
    assert_eq!(samples[1].1.name, "Batterie");
    assert!((samples[1].1.data.len() as i64 - 120_000).abs() < 50);

    // Deuxième passage : modèle en cache (pas de nouveau téléchargement), nouveau dossier.
    let events2 = Arc::new(Mutex::new(Vec::new()));
    let ev2 = events2.clone();
    let sep2 = stems::separate(&input, &root, &options, move |p| {
        ev2.lock().unwrap().push(p)
    })
    .unwrap();
    assert_eq!(*downloads.lock().unwrap(), 1);
    assert_eq!(sep2.dossier, root.join("Ma boucle - stems 2"));
    assert!(!events2
        .lock()
        .unwrap()
        .iter()
        .any(|p| matches!(p, Progress::Telechargement { .. })));

    // Un fichier vide est refusé sans laisser de dossier.
    let empty = root.join("vide.wav");
    mpc_sampler::sample::write_wav_mono(&empty, &[], 44_100).unwrap();
    assert!(stems::separate(&empty, &root, &options, |_| {}).is_err());
    assert!(!root.join("vide - stems").exists());

    let _ = std::fs::remove_dir_all(&root);
}
