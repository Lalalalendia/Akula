    use super::*;
    use crate::sync::{S3ConnectionProfile, S3Keyspace, VaultId};
    use std::io::{Cursor, Write};

    fn intent(bytes: &[u8], ns: &S3Keyspace) -> S3MultipartIntent {
        let hash = blake3::hash(bytes).to_hex().to_string();
        S3MultipartIntent {
            operation_id: OperationId::new(),
            blob_key: ns.immutable_blob_key(&hash).unwrap(),
            expected_blake3: hash,
            byte_length: bytes.len() as u64,
        }
    }

    #[test]
    fn source_hash_is_streamed_bounded_and_rewound() {
        let input = b"abc";
        let mut reader = Cursor::new(input.to_vec());
        reader.set_position(2);
        assert_eq!(hash_source(&mut reader, 3).unwrap(),
            blake3::hash(input).to_hex().to_string());
        assert_eq!(reader.position(), 0);
        assert!(matches!(hash_source(&mut reader, 2),
            Err(S3MultipartError::SourceChanged)));
        assert!(matches!(hash_source(&mut reader, MAX_BLOB_BYTES + 1),
            Err(S3MultipartError::ObjectTooLarge)));
    }

    #[test]
    fn sqlite_recovery_is_durable_and_rejects_intent_reuse() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("multipart.sqlite");
        let ns = S3Keyspace::new("akula-sync/test", VaultId::new()).unwrap();
        let op = intent(b"abc", &ns);
        let mut journal = S3MultipartJournal::open(&path).unwrap();
        assert!(journal.begin(&op).unwrap());
        assert!(!journal.begin(&op).unwrap());
        journal.mark_started(op.operation_id, "multipart-session-id").unwrap();
        journal.record_part(op.operation_id, 1, "\"part-etag\"").unwrap();
        assert!(matches!(journal.record_part(op.operation_id, 1, "\"changed\""),
            Err(S3MultipartError::Sqlite(_))));
        drop(journal);
        let mut journal = S3MultipartJournal::open(&path).unwrap();
        let status = journal.status(op.operation_id).unwrap().unwrap();
        assert_eq!(status.phase, S3MultipartPhase::Uploading);
        assert_eq!(status.upload_id.as_deref(), Some("multipart-session-id"));
        assert_eq!(status.completed_parts, 1);
        let mut altered = op.clone();
        altered.byte_length = 42;
        assert!(matches!(journal.begin(&altered),
            Err(S3MultipartError::IntentCollision)));
        let mut other = op.clone();
        other.operation_id = OperationId::new();
        assert!(matches!(journal.begin(&other),
            Err(S3MultipartError::IntentCollision)));
        assert!(journal.status(other.operation_id).unwrap().is_none());
        journal.mark_finalizing(op.operation_id, true).unwrap();
        journal.mark_verified(op.operation_id, "\"remote-etag\"").unwrap();
        assert_eq!(journal.status(op.operation_id).unwrap().unwrap().phase,
            S3MultipartPhase::Verified);
        // Content-addressed blobs are shared. Once the first operation has
        // completed, a second operation may independently verify the same key.
        assert!(journal.begin(&other).unwrap());
        assert_eq!(journal.status(other.operation_id).unwrap().unwrap().phase,
            S3MultipartPhase::Prepared);
    }

    #[test]
    fn journal_rejects_invalid_phases_and_does_not_promote_aborted_uploads() {
        let dir = tempfile::tempdir().unwrap();
        let ns = S3Keyspace::new("akula-sync/test", VaultId::new()).unwrap();
        let op = intent(b"never remotely written", &ns);
        let mut journal = S3MultipartJournal::open(&dir.path().join("phases.sqlite")).unwrap();
        assert!(journal.begin(&op).unwrap());
        assert!(matches!(
            journal.mark_finalizing(op.operation_id, true),
            Err(S3MultipartError::InvalidTransition)
        ));
        journal.mark_started(op.operation_id, "incomplete-test-mpu").unwrap();
        journal.mark_aborted(op.operation_id).unwrap();
        assert_eq!(
            journal.status(op.operation_id).unwrap().unwrap().phase,
            S3MultipartPhase::Aborted
        );
        assert!(matches!(
            journal.mark_verified(op.operation_id, "\"unexpected\""),
            Err(S3MultipartError::InvalidTransition)
        ));
        assert!(!journal.begin(&op).unwrap());
    }


    /// Allows the preflight BLAKE3 pass, then simulates disk/read failure
    /// after S3 CreateMultipartUpload has started. No editor/real vault IO.
    struct FailingSecondPass {
        reader: Cursor<Vec<u8>>,
        rewind_count: usize,
    }

    impl Read for FailingSecondPass {
        fn read(&mut self, data: &mut [u8]) -> std::io::Result<usize> {
            if self.rewind_count >= 3 {
                return Err(std::io::Error::other("synthetic source read failure"));
            }
            self.reader.read(data)
        }
    }

    impl Seek for FailingSecondPass {
        fn seek(&mut self, offset: SeekFrom) -> std::io::Result<u64> {
            if matches!(offset, SeekFrom::Start(0)) {
                self.rewind_count += 1;
            }
            self.reader.seek(offset)
        }
    }

    /// Preflight succeeds (two rewinds), but the actual upload rewind fails
    /// after the server created its MPU session.
    struct FailingUploadRewind {
        reader: Cursor<Vec<u8>>,
        rewind_count: usize,
    }

    impl Read for FailingUploadRewind {
        fn read(&mut self, data: &mut [u8]) -> std::io::Result<usize> {
            self.reader.read(data)
        }
    }

    impl Seek for FailingUploadRewind {
        fn seek(&mut self, offset: SeekFrom) -> std::io::Result<u64> {
            if matches!(offset, SeekFrom::Start(0)) {
                self.rewind_count += 1;
                if self.rewind_count >= 3 {
                    return Err(std::io::Error::other("synthetic post-create seek failure"));
                }
            }
            self.reader.seek(offset)
        }
    }

    /// Run only against disposable loopback MinIO with fresh bucket credentials.
    #[tokio::test]
    #[ignore = "requires the isolated MinIO service in sync-s3-minio.yml"]
    async fn minio_multipart_64mib_and_recovery() {
        let endpoint = std::env::var("AQ_S3_TEST_ENDPOINT").unwrap();
        assert!(endpoint.starts_with("http://127.0.0.1:")
            || endpoint.starts_with("http://localhost:"));
        let ns = S3Keyspace::new("akula-sync/multipart-ci", VaultId::new()).unwrap();
        let profile = S3ConnectionProfile {
            bucket: "akula-multipart-test".into(),
            region: "us-east-1".into(),
            endpoint: Some(endpoint),
            force_path_style: true,
        };
        let transport = AwsS3ProbeClient::connect(profile, ns.clone()).await.unwrap();
        transport.client.create_bucket().bucket("akula-multipart-test")
            .send().await.unwrap();
        let dir = tempfile::tempdir().unwrap();
        let mut reader = std::fs::OpenOptions::new().read(true).write(true).create_new(true)
            .open(dir.path().join("staged.bin")).unwrap();
        let block = vec![0xB7_u8; 1024 * 1024];
        for i in 0..65 {
            let mut part = block.clone();
            part[0] = i as u8;
            reader.write_all(&part).unwrap();
        }
        reader.write_all(b"end").unwrap();
        reader.sync_all().unwrap();
        let expected_len = 65_u64 * 1024 * 1024 + 3;
        let digest = hash_source(&mut reader, expected_len).unwrap();
        let op = S3MultipartIntent {
            operation_id: OperationId::new(),
            blob_key: ns.immutable_blob_key(&digest).unwrap(),
            expected_blake3: digest.clone(),
            byte_length: expected_len,
        };
        let journal_path = dir.path().join("transfer.sqlite");
        let mut journal = S3MultipartJournal::open(&journal_path).unwrap();
        assert_eq!(transport.upload_immutable_multipart(
            &mut journal, op.clone(), &mut reader,
        ).await.unwrap(), S3MultipartOutcome::UploadedVerified);
        assert_eq!(journal.status(op.operation_id).unwrap().unwrap().completed_parts, 9);
        assert_eq!(transport.digest_stream_bounded(&op.blob_key, expected_len)
            .await.unwrap().blake3, digest);
        assert_eq!(transport.upload_immutable_multipart(
            &mut journal, op.clone(), &mut reader,
        ).await.unwrap(), S3MultipartOutcome::AlreadyVerified);
        drop(journal);
        // Simulate lost completion ACK/checkpoint: another persisted operation
        // was finalizing, but the exact cloud blob is already fully available.
        let recovery_path = dir.path().join("recovery.sqlite");
        let mut recovery = S3MultipartJournal::open(&recovery_path).unwrap();
        assert!(recovery.begin(&op).unwrap());
        recovery.mark_finalizing(op.operation_id, false).unwrap();
        drop(recovery);
        let mut recovered = S3MultipartJournal::open(&recovery_path).unwrap();
        assert_eq!(transport.upload_immutable_multipart(
            &mut recovered, op.clone(), &mut reader,
        ).await.unwrap(), S3MultipartOutcome::RecoveredVerified);
        assert_eq!(recovered.status(op.operation_id).unwrap().unwrap().phase,
            S3MultipartPhase::Verified);

        // Untrusted same-key remote data must never be promoted merely
        // because HEAD says the key exists. Preserve the server object.
        let corrupt = intent(b"expected", &ns);
        transport.put_conditionally(
            &corrupt.blob_key, b"corrupt!", S3PutCondition::IfAbsent,
        ).await.unwrap();
        let mut genuine = Cursor::new(b"expected".to_vec());
        assert!(matches!(
            transport.upload_immutable_multipart(
                &mut recovered, corrupt.clone(), &mut genuine,
            ).await,
            Err(S3MultipartError::ContentMismatch)
        ));
        assert_eq!(recovered.status(corrupt.operation_id).unwrap().unwrap().phase,
            S3MultipartPhase::Prepared);
        assert_eq!(transport.get_bounded(&corrupt.blob_key, 32).await.unwrap().bytes,
            b"corrupt!");

        // A source with an unexpected digest must be rejected BEFORE the
        // operation is journaled and before any S3 transfer is started.
        let wrong = intent(b"original", &ns);
        let mut modified = Cursor::new(b"modified".to_vec());
        assert!(matches!(
            transport.upload_immutable_multipart(
                &mut recovered, wrong.clone(), &mut modified,
            ).await,
            Err(S3MultipartError::ContentMismatch)
        ));
        assert!(recovered.status(wrong.operation_id).unwrap().is_none());

        // A partially sent MPU with no published object is NOT replayed.
        // No create/put is attempted, even with the source still available.
        let interrupted = intent(b"pending", &ns);
        recovered.begin(&interrupted).unwrap();
        recovered.mark_started(interrupted.operation_id, "simulated-lost-mpu").unwrap();
        let mut pending_source = Cursor::new(b"pending".to_vec());
        assert!(matches!(
            transport.upload_immutable_multipart(
                &mut recovered, interrupted.clone(), &mut pending_source,
            ).await,
            Err(S3MultipartError::RecoveryRequired)
        ));
        assert_eq!(
            recovered.status(interrupted.operation_id).unwrap().unwrap().phase,
            S3MultipartPhase::Uploading
        );
        assert_eq!(transport.head(&interrupted.blob_key).await,
            Err(S3TransportError::NotFound));

        // Empty blobs are valid immutable content and never need an MPU.
        let empty = intent(b"", &ns);
        let mut empty_source = Cursor::new(Vec::new());
        assert_eq!(transport.upload_immutable_multipart(
            &mut recovered, empty.clone(), &mut empty_source,
        ).await.unwrap(), S3MultipartOutcome::UploadedVerified);
        assert_eq!(recovered.status(empty.operation_id).unwrap().unwrap().completed_parts, 0);
        assert_eq!(transport.digest_stream_bounded(&empty.blob_key, 0).await.unwrap().blake3,
            empty.expected_blake3);
        let mut independent = empty.clone();
        independent.operation_id = OperationId::new();
        let mut shared_source = Cursor::new(Vec::new());
        assert_eq!(transport.upload_immutable_multipart(
            &mut recovered, independent.clone(), &mut shared_source,
        ).await.unwrap(), S3MultipartOutcome::RecoveredVerified);
        assert_eq!(recovered.status(independent.operation_id).unwrap().unwrap().phase,
            S3MultipartPhase::Verified);
        // A provider may advertise conditional PUT while silently ignoring
        // multipart conditions. Prove If-None-Match:* is honored by COMPLETE,
        // and that the existing object cannot be overwritten.
        let guarded_key = ns.immutable_blob_key(
            &blake3::hash(b"original-guarded").to_hex().to_string(),
        ).unwrap();
        transport.put_conditionally(
            &guarded_key, b"original-guarded", S3PutCondition::IfAbsent,
        ).await.unwrap();
        let started = transport.client.create_multipart_upload()
            .bucket(&transport.bucket).key(&guarded_key).send().await.unwrap();
        let guarded_upload_id = started.upload_id().unwrap();
        let uploaded = transport.client.upload_part()
            .bucket(&transport.bucket).key(&guarded_key)
            .upload_id(guarded_upload_id).part_number(1)
            .body(ByteStream::from(b"untrusted replacement".to_vec()))
            .send().await.unwrap();
        let guarded_parts = CompletedMultipartUpload::builder().set_parts(Some(vec![
            CompletedPart::builder().part_number(1)
                .e_tag(uploaded.e_tag().unwrap()).build(),
        ])).build();
        let guarded_result = transport.client.complete_multipart_upload()
            .bucket(&transport.bucket).key(&guarded_key)
            .upload_id(guarded_upload_id).multipart_upload(guarded_parts)
            .if_none_match("*").send().await;
        let guard_error = guarded_result.err()
            .expect("MinIO must atomically refuse replacing an existing key");
        assert_eq!(guard_error.as_service_error().and_then(|e| e.code()),
            Some("PreconditionFailed"));
        assert_eq!(transport.get_bounded(&guarded_key, 128).await.unwrap().bytes,
            b"original-guarded");
        // A failed conditional Complete may leave an MPU session behind.
        // Abort the disposable session; never issue DeleteObject.
        let _ = transport.client.abort_multipart_upload()
            .bucket(&transport.bucket).key(&guarded_key)
            .upload_id(guarded_upload_id).send().await;

        // Exercise the transport's explicit abort path, including its
        // durable state transition. The object itself must remain absent.
        let cancelled = intent(b"cancelled-multipart", &ns);
        assert!(recovered.begin(&cancelled).unwrap());
        let begun = transport.client.create_multipart_upload()
            .bucket(&transport.bucket).key(&cancelled.blob_key).send().await.unwrap();
        let cancelled_upload_id = begun.upload_id().unwrap();
        recovered.mark_started(cancelled.operation_id, cancelled_upload_id).unwrap();
        transport.abort_unfinished(
            &mut recovered, cancelled.operation_id, &cancelled.blob_key,
            cancelled_upload_id,
        ).await;
        assert_eq!(recovered.status(cancelled.operation_id).unwrap().unwrap().phase,
            S3MultipartPhase::Aborted);
        assert_eq!(transport.head(&cancelled.blob_key).await,
            Err(S3TransportError::NotFound));
        // Inject actual source read failure AFTER CreateMultipartUpload.
        // The service must abort that session, leave no completed object,
        // and durably record Aborted, not count bytes as synchronized.
        let failed_bytes = vec![0x55_u8; SMALL_PUT_BYTES as usize + 1];
        let failed = intent(&failed_bytes, &ns);
        let mut failed_source = FailingSecondPass {
            reader: Cursor::new(failed_bytes),
            rewind_count: 0,
        };
        assert!(matches!(
            transport.upload_immutable_multipart(
                &mut recovered, failed.clone(), &mut failed_source,
            ).await,
            Err(S3MultipartError::Source(_))
        ));
        assert_eq!(recovered.status(failed.operation_id).unwrap().unwrap().phase,
            S3MultipartPhase::Aborted);
        assert_eq!(transport.head(&failed.blob_key).await,
            Err(S3TransportError::NotFound));

        // Regression: hash preflight passed but the upload input cannot
        // rewind after the remote session exists. Must abort that MPU.
        let failed_seek = intent(
            &vec![0x73_u8; SMALL_PUT_BYTES as usize + 1], &ns,
        );
        let mut failing_seek = FailingUploadRewind {
            reader: Cursor::new(vec![0x73_u8; SMALL_PUT_BYTES as usize + 1]),
            rewind_count: 0,
        };
        assert!(matches!(
            transport.upload_immutable_multipart(
                &mut recovered, failed_seek.clone(), &mut failing_seek,
            ).await,
            Err(S3MultipartError::Source(_))
        ));
        assert_eq!(recovered.status(failed_seek.operation_id).unwrap().unwrap().phase,
            S3MultipartPhase::Aborted);
        assert_eq!(transport.head(&failed_seek.blob_key).await,
            Err(S3TransportError::NotFound));

        // SQLite rejected the first UploadId checkpoint AFTER the S3
        // CreateMultipartUpload call. Abort with in-memory UploadId and
        // transition Prepared -> Aborted only if S3 confirms cancellation.
        recovered.db.execute_batch(
            "CREATE TEMP TRIGGER inject_start_failure
             BEFORE UPDATE OF phase ON s3_multipart_uploads
             WHEN OLD.phase=0 AND NEW.phase=1
             BEGIN SELECT RAISE(ABORT, 'injected start failure'); END;",
        ).unwrap();
        let rejected = intent(&vec![0x74_u8; SMALL_PUT_BYTES as usize + 1], &ns);
        let mut rejected_source = Cursor::new(vec![0x74_u8; SMALL_PUT_BYTES as usize + 1]);
        assert!(matches!(
            transport.upload_immutable_multipart(
                &mut recovered, rejected.clone(), &mut rejected_source,
            ).await,
            Err(S3MultipartError::Sqlite(_))
        ));
        assert_eq!(recovered.status(rejected.operation_id).unwrap().unwrap().phase,
            S3MultipartPhase::Aborted);
        recovered.db.execute_batch("DROP TRIGGER inject_start_failure;").unwrap();

        // SQLite rejected the Finalizing checkpoint AFTER upload parts.
        // No CompleteMultipartUpload request is permitted before the durable
        // transition; AbortMultipartUpload must run instead.
        recovered.db.execute_batch(
            "CREATE TEMP TRIGGER inject_finalize_failure
             BEFORE UPDATE OF phase ON s3_multipart_uploads
             WHEN OLD.phase=1 AND NEW.phase=2
             BEGIN SELECT RAISE(ABORT, 'injected finalize failure'); END;",
        ).unwrap();
        let blocked = intent(&vec![0x75_u8; SMALL_PUT_BYTES as usize + 1], &ns);
        let mut blocked_source = Cursor::new(vec![0x75_u8; SMALL_PUT_BYTES as usize + 1]);
        assert!(matches!(
            transport.upload_immutable_multipart(
                &mut recovered, blocked.clone(), &mut blocked_source,
            ).await,
            Err(S3MultipartError::Sqlite(_))
        ));
        assert_eq!(recovered.status(blocked.operation_id).unwrap().unwrap().phase,
            S3MultipartPhase::Aborted);
        recovered.db.execute_batch("DROP TRIGGER inject_finalize_failure;").unwrap();

        // Verify not just absence of completed objects, but actual lack of
        // incomplete MPU sessions after every injected failure and abort.
        for object in [&failed_seek, &rejected, &blocked, &failed, &cancelled] {
            assert_eq!(transport.head(&object.blob_key).await,
                Err(S3TransportError::NotFound));
            let pending = transport.client.list_multipart_uploads()
                .bucket(&transport.bucket).prefix(&object.blob_key)
                .send().await.unwrap();
            assert!(!pending.uploads().iter().any(|upload| {
                upload.key() == Some(object.blob_key.as_str())
            }), "unaborted MPU session for {:?}", object.operation_id);
        }
    }
