use std::hint::black_box;

use bytes::{Bytes, BytesMut};
use cockpit_proto::{
    ChannelEvent, CockpitClient, CockpitCodec, ControlMessage, Frame, InitOptions, ServerInfo,
};
use criterion::{BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};
use serde_json::Map;
use tokio::sync::mpsc;
use tokio_util::codec::{Decoder, Encoder};

fn bench_codec(c: &mut Criterion) {
    let mut group = c.benchmark_group("cockpit_codec");

    for size in [64usize, 4096, 65536] {
        let payload = Bytes::from(vec![b'x'; size]);
        let frame = Frame::channel("ch-1", payload);
        group.throughput(Throughput::Bytes(size as u64));

        group.bench_with_input(BenchmarkId::new("encode", size), &frame, |b, f| {
            let mut codec = CockpitCodec::new();
            let mut dst = BytesMut::with_capacity(size + 32);
            b.iter(|| {
                dst.clear();
                codec.encode(black_box(f.clone()), &mut dst).unwrap();
                black_box(dst.len());
            });
        });

        let mut encoded = BytesMut::new();
        CockpitCodec::new()
            .encode(frame.clone(), &mut encoded)
            .unwrap();
        let encoded_bytes = encoded.freeze();

        group.bench_with_input(
            BenchmarkId::new("decode", size),
            &encoded_bytes,
            |b, raw| {
                let mut codec = CockpitCodec::new();
                b.iter(|| {
                    let mut buf = BytesMut::from(raw.as_ref());
                    let f = codec.decode(&mut buf).unwrap().unwrap();
                    black_box(f);
                });
            },
        );

        let ws_body = CockpitCodec::new().encode_ws_frame(frame.clone()).unwrap();
        group.bench_with_input(
            BenchmarkId::new("ws_decode_zero_copy", size),
            &ws_body,
            |b, raw| {
                let mut codec = CockpitCodec::new();
                b.iter(|| {
                    let f = codec.decode_ws_bytes(black_box(raw.clone())).unwrap();
                    black_box(f);
                });
            },
        );
    }

    // Coalesced batch of 64 1KiB frames
    let mut batch = BytesMut::new();
    let mut codec = CockpitCodec::new();
    let sample = Frame::channel("stream-1", Bytes::from(vec![b'a'; 1024]));
    for _ in 0..64 {
        codec.encode(sample.clone(), &mut batch).unwrap();
    }
    let batch_bytes = batch.freeze();
    group.throughput(Throughput::Bytes(64 * 1024));
    group.bench_function("decode_coalesced_64x1k", |b| {
        let mut codec = CockpitCodec::new();
        b.iter(|| {
            let mut buf = BytesMut::from(batch_bytes.as_ref());
            let mut n = 0usize;
            while let Some(f) = codec.decode(&mut buf).unwrap() {
                black_box(f);
                n += 1;
            }
            assert_eq!(n, 64);
        });
    });

    group.finish();
}

fn bench_mux_throughput(c: &mut Criterion) {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .worker_threads(2)
        .build()
        .unwrap();

    let mut group = c.benchmark_group("cockpit_mux");
    group.throughput(Throughput::Elements(1000));

    group.bench_function("dispatch_1000_frames_4_channels", |b| {
        b.iter(|| {
            rt.block_on(async {
                let (c2s_tx, mut c2s_rx) = mpsc::channel(2048);
                let (s2c_tx, s2c_rx) = mpsc::channel(2048);

                let server = tokio::spawn(async move {
                    let _ = c2s_rx.recv().await.unwrap();
                    let init = ControlMessage::Init(ServerInfo {
                        version: 1,
                        host: Some("bench".into()),
                        ..Default::default()
                    });
                    s2c_tx
                        .send(Frame::control(init.to_json_bytes().unwrap()))
                        .await
                        .unwrap();
                    (c2s_rx, s2c_tx)
                });

                let client = CockpitClient::connect(c2s_tx, s2c_rx, InitOptions::default())
                    .await
                    .unwrap();
                let (mut s_rx, s_tx) = server.await.unwrap();

                let mut channels = Vec::new();
                for _ in 0..4 {
                    let c = client.clone();
                    let handle = tokio::spawn(async move {
                        c.open_raw_channel("stream", Map::new()).await.unwrap().0
                    });
                    let open = s_rx.recv().await.unwrap();
                    let ControlMessage::Open { channel, .. } =
                        ControlMessage::from_json_bytes(&open.payload).unwrap()
                    else {
                        panic!();
                    };
                    s_tx.send(Frame::control(
                        ControlMessage::Ready {
                            channel,
                            extra: Map::new(),
                        }
                        .to_json_bytes()
                        .unwrap(),
                    ))
                    .await
                    .unwrap();
                    channels.push(handle.await.unwrap());
                }

                let payload = Bytes::from_static(b"telemetry-sample-payload-line\n");
                let ids: Vec<String> = channels.iter().map(|ch| ch.id().to_owned()).collect();
                let feeder = tokio::spawn(async move {
                    for i in 0..1000 {
                        let ch_id = ids[i % 4].clone();
                        s_tx.send(Frame::channel(ch_id, payload.clone()))
                            .await
                            .unwrap();
                    }
                });

                let mut consumers = Vec::new();
                for mut ch in channels {
                    consumers.push(tokio::spawn(async move {
                        let mut got = 0usize;
                        while got < 250 {
                            if let Some(ChannelEvent::Data(_)) = ch.recv().await {
                                got += 1;
                            } else {
                                break;
                            }
                        }
                        got
                    }));
                }

                feeder.await.unwrap();
                for cons in consumers {
                    assert_eq!(cons.await.unwrap(), 250);
                }
                client.shutdown().await;
            });
        });
    });

    group.finish();
}

criterion_group!(benches, bench_codec, bench_mux_throughput);
criterion_main!(benches);
