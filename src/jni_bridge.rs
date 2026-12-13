use std::path::PathBuf;
use std::sync::OnceLock;

use jni::objects::{JByteArray, JClass, JObject, JObjectArray, JString, JValue};
use jni::sys::{jboolean, jbyteArray, jint, JNI_TRUE};
use jni::{JNIEnv, JavaVM};

use crate::core::chip::identify_card_family;
use crate::core::mifare::{
    build_safe_cuid_block0, merged_key_dictionary, validate_sector_trailer_access_bits,
    MifareClassicDump, MifareSectorDump, UltralightDump, STANDARD_MIFARE_KEYS,
};
use crate::core::ndef::{encode_ndef_message, parse_ndef_message};
use crate::core::vault::{
    now_unix_secs, AccessCardProfile, CardCategory, IsoDepInfo,
};
use crate::hardware::{
    global_runtime, init_runtime_storage, HardwareCapabilities, NfcOperationMode, WorkbenchOutcome,
};

static JVM: OnceLock<JavaVM> = OnceLock::new();

pub fn request_android_nfc_mode(enable_reader_poll: bool) {
    let Some(jvm) = JVM.get() else {
        return;
    };
    let Ok(mut env) = jvm.attach_current_thread() else {
        return;
    };
    let mode_val: jint = if enable_reader_poll { 1 } else { 0 };
    let _ = env.call_static_method(
        "id/kuncinfc/app/NfcBridge",
        "applyHardwareMode",
        "(I)V",
        &[JValue::Int(mode_val)],
    );
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
    }
}

#[no_mangle]
pub extern "system" fn Java_id_kuncinfc_app_NfcBridge_nativeInit(
    mut env: JNIEnv,
    _class: JClass,
    files_dir: JString,
    nfc_supported: jboolean,
    nfc_enabled: jboolean,
    hce_supported: jboolean,
) -> jint {
    if JVM.get().is_none() {
        if let Ok(vm) = env.get_java_vm() {
            let _ = JVM.set(vm);
        }
    }

    let dir_str: String = env
        .get_string(&files_dir)
        .map(|s| s.into())
        .unwrap_or_else(|_| String::from("/data/local/tmp"));

    let caps = HardwareCapabilities {
        nfc_supported: nfc_supported == JNI_TRUE,
        nfc_enabled: nfc_enabled == JNI_TRUE,
        hce_supported: hce_supported == JNI_TRUE,
        is_desktop_simulator: false,
    };
    init_runtime_storage(PathBuf::from(dir_str), caps);

    if let Ok(rt) = global_runtime().lock() {
        if matches!(rt.mode, NfcOperationMode::IdleHce) {
            0
        } else {
            1
        }
    } else {
        0
    }
}

#[no_mangle]
pub extern "system" fn Java_id_kuncinfc_app_NfcBridge_nativeUpdateAdapterState(
    _env: JNIEnv,
    _class: JClass,
    nfc_enabled: jboolean,
) {
    if let Ok(mut rt) = global_runtime().lock() {
        rt.capabilities.nfc_enabled = nfc_enabled == JNI_TRUE;
        rt.notify_ui();
    }
}

#[no_mangle]
pub extern "system" fn Java_id_kuncinfc_app_NfcBridge_nativeProcessCommandApdu<'local>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
    files_dir: JString<'local>,
    command_apdu: JByteArray<'local>,
) -> jbyteArray {
    let mut env = env;
    let dir_opt: Option<PathBuf> = env
        .get_string(&files_dir)
        .ok()
        .map(|s| PathBuf::from(String::from(s)));

    let cmd_bytes = env.convert_byte_array(&command_apdu).unwrap_or_default();

    let response = if let Ok(mut rt) = global_runtime().lock() {
        if let Some(dir) = dir_opt {
            if rt.vault.cards.is_empty() && rt.storage_dir != dir {
                rt.storage_dir = dir;
            }
        }
        rt.handle_incoming_apdu(&cmd_bytes)
    } else {
        vec![0x6F, 0x00]
    };

    env.byte_array_from_slice(&response)
        .map(|arr| arr.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_id_kuncinfc_app_NfcBridge_nativeOnHceDeactivated(
    _env: JNIEnv,
    _class: JClass,
    reason: jint,
) {
    if let Ok(mut rt) = global_runtime().lock() {
        rt.handle_hce_deactivated(reason);
    }
}

#[no_mangle]
pub extern "system" fn Java_id_kuncinfc_app_NfcBridge_nativeOnTagDiscovered(
    mut env: JNIEnv,
    _class: JClass,
    tag: JObject,
) {
    let current_mode = if let Ok(rt) = global_runtime().lock() {
        rt.mode.clone()
    } else {
        return;
    };

    match current_mode {
        NfcOperationMode::IdleHce => {}
        NfcOperationMode::ScanningOriginal { custom_keys, .. } => {
            let outcome = read_tag_over_jni(&mut env, &tag, &custom_keys);
            if let Ok(mut rt) = global_runtime().lock() {
                rt.last_outcome = outcome;
                rt.set_mode(NfcOperationMode::IdleHce);
            }
        }
        NfcOperationMode::WritingBackup {
            source_card,
            write_cuid_block0,
            allow_same_uid_overwrite,
            ..
        } => {
            let outcome = write_tag_over_jni(
                &mut env,
                &tag,
                &source_card,
                write_cuid_block0,
                allow_same_uid_overwrite,
            );
            if let Ok(mut rt) = global_runtime().lock() {
                rt.last_outcome = outcome;
                rt.set_mode(NfcOperationMode::IdleHce);
            }
        }
    }
}

fn clear_jni_exception(env: &mut JNIEnv, label: &str) -> Result<(), String> {
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
        return Err(format!("Operasi NFC gagal atau kartu terlepas saat {}.", label));
    }
    Ok(())
}

fn safe_close_tech(env: &mut JNIEnv, tech_obj: &JObject) {
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
    }
    let _ = env.call_method(tech_obj, "close", "()V", &[]);
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
    }
}

fn extract_tag_uid_and_techs(
    env: &mut JNIEnv,
    tag: &JObject,
) -> Result<(Vec<u8>, Vec<String>), String> {
    let uid_obj = env
        .call_method(tag, "getId", "()[B", &[])
        .map_err(|e| format!("Gagal memanggil Tag.getId: {}", e))?
        .l()
        .map_err(|e| format!("Nilai Tag.getId bukan objek: {}", e))?;
    clear_jni_exception(env, "membaca UID kartu")?;

    let uid = if uid_obj.is_null() {
        Vec::new()
    } else {
        let arr = JByteArray::from(uid_obj);
        env.convert_byte_array(&arr).unwrap_or_default()
    };

    let techs_obj = env
        .call_method(tag, "getTechList", "()[Ljava/lang/String;", &[])
        .map_err(|e| format!("Gagal memanggil Tag.getTechList: {}", e))?
        .l()
        .map_err(|e| format!("Nilai Tag.getTechList bukan array: {}", e))?;
    clear_jni_exception(env, "membaca daftar teknologi kartu")?;

    let mut techs = Vec::new();
    if !techs_obj.is_null() {
        let arr = JObjectArray::from(techs_obj);
        let len = env.get_array_length(&arr).unwrap_or(0);
        for i in 0..len {
            if let Ok(elem) = env.get_object_array_element(&arr, i) {
                if !elem.is_null() {
                    let jstr = JString::from(elem);
                    let parsed_str: Option<String> =
                        env.get_string(&jstr).ok().map(|s| s.into());
                    if let Some(s) = parsed_str {
                        techs.push(s);
                    }
                }
            }
        }
    }

    Ok((uid, techs))
}

fn read_tag_over_jni(
    env: &mut JNIEnv,
    tag: &JObject,
    custom_keys: &[[u8; 6]],
) -> WorkbenchOutcome {
    let (uid, techs) = match extract_tag_uid_and_techs(env, tag) {
        Ok(pair) => pair,
        Err(detail) => {
            return WorkbenchOutcome::Error {
                title: String::from("Gagal Membaca Identitas Dasar Kartu"),
                detail,
                recovery_hint: String::from(
                    "Pastikan kartu tetap menempel rata di bagian antena NFC belakang ponsel.",
                ),
            };
        }
    };

    let has_tech = |suffix: &str| techs.iter().any(|t| t.ends_with(suffix));

    let mut atqa: Option<[u8; 2]> = None;
    let mut sak: Option<u8> = None;

    if has_tech(".NfcA") {
        if let Ok(nfca_val) = env.call_static_method(
            "android/nfc/tech/NfcA",
            "get",
            "(Landroid/nfc/Tag;)Landroid/nfc/tech/NfcA;",
            &[JValue::Object(tag)],
        ) {
            if let Ok(nfca) = nfca_val.l() {
                if !nfca.is_null() {
                    if let Ok(atqa_obj) = env.call_method(&nfca, "getAtqa", "()[B", &[]) {
                        if let Ok(obj) = atqa_obj.l() {
                            if !obj.is_null() {
                                let arr = JByteArray::from(obj);
                                if let Ok(bytes) = env.convert_byte_array(&arr) {
                                    if bytes.len() == 2 {
                                        atqa = Some([bytes[0], bytes[1]]);
                                    }
                                }
                            }
                        }
                    }
                    let _ = clear_jni_exception(env, "getAtqa");
                    if let Ok(sak_val) = env.call_method(&nfca, "getSak", "()S", &[]) {
                        if let Ok(s) = sak_val.s() {
                            sak = Some((s & 0xFF) as u8);
                        }
                    }
                    let _ = clear_jni_exception(env, "getSak");
                }
            }
        }
    }

    let mut ndef_records = Vec::new();
    if has_tech(".Ndef") {
        if let Ok(ndef_val) = env.call_static_method(
            "android/nfc/tech/Ndef",
            "get",
            "(Landroid/nfc/Tag;)Landroid/nfc/tech/Ndef;",
            &[JValue::Object(tag)],
        ) {
            if let Ok(ndef_obj) = ndef_val.l() {
                if !ndef_obj.is_null() {
                    let _ = env.call_method(&ndef_obj, "connect", "()V", &[]);
                    if clear_jni_exception(env, "Ndef.connect").is_ok() {
                        if let Ok(msg_val) = env.call_method(
                            &ndef_obj,
                            "getNdefMessage",
                            "()Landroid/nfc/NdefMessage;",
                            &[],
                        ) {
                            if clear_jni_exception(env, "Ndef.getNdefMessage").is_ok() {
                                if let Ok(msg_obj) = msg_val.l() {
                                    if !msg_obj.is_null() {
                                        if let Ok(raw_val) =
                                            env.call_method(&msg_obj, "toByteArray", "()[B", &[])
                                        {
                                            if let Ok(raw_obj) = raw_val.l() {
                                                if !raw_obj.is_null() {
                                                    let arr = JByteArray::from(raw_obj);
                                                    if let Ok(bytes) = env.convert_byte_array(&arr)
                                                    {
                                                        if let Ok(parsed) =
                                                            parse_ndef_message(&bytes)
                                                        {
                                                            ndef_records = parsed;
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    safe_close_tech(env, &ndef_obj);
                }
            }
        }
    }

    let mut mifare_classic: Option<MifareClassicDump> = None;
    if has_tech(".MifareClassic") {
        match read_mifare_classic_jni(env, tag, custom_keys) {
            Ok(dump) => mifare_classic = Some(dump),
            Err(err_msg) => {
                return WorkbenchOutcome::Error {
                    title: String::from("Pembacaan Sektor MIFARE Classic Terputus"),
                    detail: err_msg,
                    recovery_hint: String::from(
                        "Tahan kartu menempel penuh selama 2 sampai 3 detik hingga seluruh sektor selesai dipindai.",
                    ),
                };
            }
        }
    }

    let mut ultralight: Option<UltralightDump> = None;
    if has_tech(".MifareUltralight") {
        if let Ok(ul) = read_ultralight_jni(env, tag) {
            ultralight = Some(ul);
        }
    }

    let mut iso_dep: Option<IsoDepInfo> = None;
    if has_tech(".IsoDep") {
        if let Ok(info) = read_isodep_jni(env, tag) {
            iso_dep = Some(info);
        }
    }

    let ul_pages = ultralight.as_ref().map(|u| u.pages.len()).unwrap_or(0);
    let family = identify_card_family(uid.len(), atqa, sak, &techs, ul_pages);
    let default_name = format!(
        "Kartu {}",
        crate::core::hex_util::bytes_to_hex_upper(&uid)
    );

    WorkbenchOutcome::ScanSuccess(AccessCardProfile {
        id: String::new(),
        name: default_name,
        category: CardCategory::Apartemen,
        location_note: String::new(),
        uid,
        atqa,
        sak,
        techs,
        family,
        ndef_records,
        mifare_classic,
        ultralight,
        iso_dep,
        custom_hce_aid: None,
        custom_apdu_rules: Vec::new(),
        saved_at_unix_secs: now_unix_secs(),
        last_used_unix_secs: None,
    })
}

fn read_mifare_classic_jni(
    env: &mut JNIEnv,
    tag: &JObject,
    custom_keys: &[[u8; 6]],
) -> Result<MifareClassicDump, String> {
    let mc_obj = env
        .call_static_method(
            "android/nfc/tech/MifareClassic",
            "get",
            "(Landroid/nfc/Tag;)Landroid/nfc/tech/MifareClassic;",
            &[JValue::Object(tag)],
        )
        .map_err(|e| format!("MifareClassic.get gagal: {}", e))?
        .l()
        .map_err(|e| format!("Objek MifareClassic tidak valid: {}", e))?;
    clear_jni_exception(env, "MifareClassic.get")?;

    if mc_obj.is_null() {
        return Err(String::from(
            "Chipset NFC ponsel ini tidak mendukung MIFARE Classic secara perangkat keras.",
        ));
    }

    let _ = env.call_method(&mc_obj, "connect", "()V", &[]);
    if let Err(e) = clear_jni_exception(env, "menghubungkan MifareClassic") {
        safe_close_tech(env, &mc_obj);
        return Err(e);
    }

    let size_bytes = env
        .call_method(&mc_obj, "getSize", "()I", &[])
        .and_then(|v| v.i())
        .unwrap_or(1024) as usize;
    let _ = clear_jni_exception(env, "getSize");

    let sector_count = env
        .call_method(&mc_obj, "getSectorCount", "()I", &[])
        .and_then(|v| v.i())
        .unwrap_or(16)
        .clamp(1, 40);
    let _ = clear_jni_exception(env, "getSectorCount");

    let dictionary = merged_key_dictionary(custom_keys);
    let mut sectors = Vec::with_capacity(sector_count as usize);

    for sec in 0..sector_count {
        if let Ok(mut rt) = global_runtime().lock() {
            if let NfcOperationMode::ScanningOriginal { progress_note, .. } = &mut rt.mode {
                *progress_note = format!("Memindai sektor {}/{}...", sec + 1, sector_count);
            }
            rt.notify_ui();
        }

        let mut found_key_a: Option<[u8; 6]> = None;
        let mut found_key_b: Option<[u8; 6]> = None;

        for key in &dictionary {
            let Ok(key_arr) = env.byte_array_from_slice(key) else {
                continue;
            };
            let key_obj = JObject::from(key_arr);
            let auth_res = env
                .call_method(
                    &mc_obj,
                    "authenticateSectorWithKeyA",
                    "(I[B)Z",
                    &[JValue::Int(sec), JValue::Object(&key_obj)],
                )
                .and_then(|v| v.z())
                .unwrap_or(false);

            if clear_jni_exception(env, "autentikasi Key A").is_err() {
                safe_close_tech(env, &mc_obj);
                return Err(format!(
                    "Kartu bergerak atau keluar jangkauan saat membaca sektor {}.",
                    sec
                ));
            }
            if auth_res {
                found_key_a = Some(*key);
                break;
            }
        }

        for key in &dictionary {
            let Ok(key_arr) = env.byte_array_from_slice(key) else {
                continue;
            };
            let key_obj = JObject::from(key_arr);
            let auth_res = env
                .call_method(
                    &mc_obj,
                    "authenticateSectorWithKeyB",
                    "(I[B)Z",
                    &[JValue::Int(sec), JValue::Object(&key_obj)],
                )
                .and_then(|v| v.z())
                .unwrap_or(false);

            if clear_jni_exception(env, "autentikasi Key B").is_err() {
                safe_close_tech(env, &mc_obj);
                return Err(format!(
                    "Kartu terlepas saat memeriksa Key B pada sektor {}.",
                    sec
                ));
            }
            if auth_res {
                found_key_b = Some(*key);
                break;
            }
        }

        // Re-authenticate with Key A if found so block reads use the active session cleanly.
        if let Some(ka) = found_key_a {
            if let Ok(key_arr) = env.byte_array_from_slice(&ka) {
                let key_obj = JObject::from(key_arr);
                let _ = env.call_method(
                    &mc_obj,
                    "authenticateSectorWithKeyA",
                    "(I[B)Z",
                    &[JValue::Int(sec), JValue::Object(&key_obj)],
                );
                let _ = clear_jni_exception(env, "re-auth Key A");
            }
        }

        let authenticated = found_key_a.is_some() || found_key_b.is_some();
        let mut blocks = Vec::new();

        if authenticated {
            let first_block = env
                .call_method(&mc_obj, "sectorToBlock", "(I)I", &[JValue::Int(sec)])
                .and_then(|v| v.i())
                .unwrap_or(sec * 4);
            let block_count = env
                .call_method(
                    &mc_obj,
                    "getBlockCountInSector",
                    "(I)I",
                    &[JValue::Int(sec)],
                )
                .and_then(|v| v.i())
                .unwrap_or(4);
            let _ = clear_jni_exception(env, "hitung indeks blok");

            for offset in 0..block_count {
                let blk_idx = first_block + offset;
                let blk_val = env.call_method(
                    &mc_obj,
                    "readBlock",
                    "(I)[B",
                    &[JValue::Int(blk_idx)],
                );
                if clear_jni_exception(env, "readBlock").is_err() {
                    break;
                }
                if let Ok(val) = blk_val {
                    if let Ok(obj) = val.l() {
                        if !obj.is_null() {
                            let arr = JByteArray::from(obj);
                            if let Ok(raw) = env.convert_byte_array(&arr) {
                                if raw.len() == 16 {
                                    let mut b16 = [0u8; 16];
                                    b16.copy_from_slice(&raw);
                                    // Sector trailer reads mask Key A as zeros; restore known keys into dump.
                                    if offset + 1 == block_count {
                                        if let Some(ka) = found_key_a {
                                            b16[0..6].copy_from_slice(&ka);
                                        }
                                        if let Some(kb) = found_key_b {
                                            b16[10..16].copy_from_slice(&kb);
                                        }
                                    }
                                    blocks.push(b16);
                                }
                            }
                        }
                    }
                }
            }
        }

        sectors.push(MifareSectorDump {
            sector_index: sec as u8,
            authenticated,
            key_a: found_key_a,
            key_b: found_key_b,
            blocks,
        });
    }

    safe_close_tech(env, &mc_obj);
    Ok(MifareClassicDump {
        size_bytes,
        sectors,
    })
}

fn read_ultralight_jni(env: &mut JNIEnv, tag: &JObject) -> Result<UltralightDump, String> {
    let ul_obj = env
        .call_static_method(
            "android/nfc/tech/MifareUltralight",
            "get",
            "(Landroid/nfc/Tag;)Landroid/nfc/tech/MifareUltralight;",
            &[JValue::Object(tag)],
        )
        .map_err(|e| format!("MifareUltralight.get gagal: {}", e))?
        .l()
        .map_err(|e| format!("Objek Ultralight tidak valid: {}", e))?;
    clear_jni_exception(env, "MifareUltralight.get")?;

    if ul_obj.is_null() {
        return Err(String::from("Objek MifareUltralight kosong."));
    }

    let _ = env.call_method(&ul_obj, "connect", "()V", &[]);
    if let Err(e) = clear_jni_exception(env, "Ultralight.connect") {
        safe_close_tech(env, &ul_obj);
        return Err(e);
    }

    let ul_type = env
        .call_method(&ul_obj, "getType", "()I", &[])
        .and_then(|v| v.i())
        .unwrap_or(1);
    let _ = clear_jni_exception(env, "Ultralight.getType");

    let mut pages: Vec<[u8; 4]> = Vec::new();
    let mut page_offset = 0i32;

    // Read 4 pages (16 bytes) at a time up to NTAG216 limit (232 pages) until chip boundary NAKs.
    while page_offset < 228 {
        let res = env.call_method(
            &ul_obj,
            "readPages",
            "(I)[B",
            &[JValue::Int(page_offset)],
        );
        if clear_jni_exception(env, "Ultralight.readPages").is_err() {
            break;
        }
        let Ok(val) = res else { break };
        let Ok(obj) = val.l() else { break };
        if obj.is_null() {
            break;
        }
        let arr = JByteArray::from(obj);
        let Ok(bytes) = env.convert_byte_array(&arr) else {
            break;
        };
        if bytes.len() < 16 {
            break;
        }
        for chunk in bytes[..16].chunks_exact(4) {
            pages.push([chunk[0], chunk[1], chunk[2], chunk[3]]);
        }
        page_offset += 4;
    }

    safe_close_tech(env, &ul_obj);
    let tag_variant = if pages.len() >= 220 {
        String::from("NTAG216 / Ultralight Besar")
    } else if pages.len() >= 130 {
        String::from("NTAG215")
    } else if pages.len() >= 44 {
        String::from("NTAG213 / Ultralight C")
    } else if ul_type == 2 {
        String::from("MIFARE Ultralight C")
    } else {
        String::from("MIFARE Ultralight")
    };

    Ok(UltralightDump { tag_variant, pages })
}

fn read_isodep_jni(env: &mut JNIEnv, tag: &JObject) -> Result<IsoDepInfo, String> {
    let iso_obj = env
        .call_static_method(
            "android/nfc/tech/IsoDep",
            "get",
            "(Landroid/nfc/Tag;)Landroid/nfc/tech/IsoDep;",
            &[JValue::Object(tag)],
        )
        .map_err(|e| format!("IsoDep.get gagal: {}", e))?
        .l()
        .map_err(|e| format!("Objek IsoDep tidak valid: {}", e))?;
    clear_jni_exception(env, "IsoDep.get")?;

    if iso_obj.is_null() {
        return Err(String::from("Objek IsoDep kosong."));
    }

    let mut historical_bytes = Vec::new();
    if let Ok(hb_val) = env.call_method(&iso_obj, "getHistoricalBytes", "()[B", &[]) {
        if let Ok(obj) = hb_val.l() {
            if !obj.is_null() {
                let arr = JByteArray::from(obj);
                historical_bytes = env.convert_byte_array(&arr).unwrap_or_default();
            }
        }
    }
    let _ = clear_jni_exception(env, "getHistoricalBytes");

    let mut hi_layer_response = Vec::new();
    if let Ok(hl_val) = env.call_method(&iso_obj, "getHiLayerResponse", "()[B", &[]) {
        if let Ok(obj) = hl_val.l() {
            if !obj.is_null() {
                let arr = JByteArray::from(obj);
                hi_layer_response = env.convert_byte_array(&arr).unwrap_or_default();
            }
        }
    }
    let _ = clear_jni_exception(env, "getHiLayerResponse");

    Ok(IsoDepInfo {
        historical_bytes,
        hi_layer_response,
    })
}

fn write_tag_over_jni(
    env: &mut JNIEnv,
    tag: &JObject,
    source: &AccessCardProfile,
    write_cuid_block0: bool,
    allow_same_uid_overwrite: bool,
) -> WorkbenchOutcome {
    let (target_uid, target_techs) = match extract_tag_uid_and_techs(env, tag) {
        Ok(pair) => pair,
        Err(detail) => {
            return WorkbenchOutcome::Error {
                title: String::from("Kartu Tujuan Tidak Terbaca"),
                detail,
                recovery_hint: String::from(
                    "Tempelkan kartu/stiker NFC kosong dengan stabil pada bagian belakang ponsel.",
                ),
            };
        }
    };

    if !allow_same_uid_overwrite && !target_uid.is_empty() && target_uid == source.uid {
        return WorkbenchOutcome::Error {
            title: String::from("Perlindungan Kartu Asli Aktif"),
            detail: String::from(
                "UID kartu yang ditempelkan sama persis dengan kartu sumber. Penulisan dibatalkan agar tidak menimpa kartu asli Anda.",
            ),
            recovery_hint: String::from(
                "Gunakan kartu cadangan kosong yang berbeda, atau centang izin timpa UID yang sama bila kartu ini memang kartu CUID cadangan Anda.",
            ),
        };
    }

    let has_target_tech = |suffix: &str| target_techs.iter().any(|t| t.ends_with(suffix));
    let mut actions_done = Vec::new();

    if let Some(mc_dump) = &source.mifare_classic {
        if !has_target_tech(".MifareClassic") {
            return WorkbenchOutcome::Error {
                title: String::from("Jenis Kartu Kosong Tidak Cocok"),
                detail: String::from(
                    "Kartu sumber adalah MIFARE Classic, sedangkan kartu tujuan bukan MIFARE Classic / CUID.",
                ),
                recovery_hint: String::from(
                    "Siapkan kartu kosong tipe CUID (Gen2) 13.56 MHz 1K untuk menduplikat kartu akses MIFARE Classic.",
                ),
            };
        }
        match write_mifare_classic_jni(env, tag, source, mc_dump, write_cuid_block0) {
            Ok(msg) => actions_done.push(msg),
            Err(detail) => {
                return WorkbenchOutcome::Error {
                    title: String::from("Penulisan Sektor MIFARE Gagal"),
                    detail,
                    recovery_hint: String::from(
                        "Pastikan kartu tujuan adalah kartu CUID kosong yang belum dikunci permanen dan tahan posisi kartu selama penulisan.",
                    ),
                };
            }
        }
    } else if let Some(ul_dump) = &source.ultralight {
        if has_target_tech(".MifareUltralight") {
            match write_ultralight_pages_jni(env, tag, ul_dump) {
                Ok(msg) => actions_done.push(msg),
                Err(detail) => {
                    return WorkbenchOutcome::Error {
                        title: String::from("Penulisan Halaman Ultralight/NTAG Gagal"),
                        detail,
                        recovery_hint: String::from(
                            "Gunakan stiker/kartu NTAG213/215/216 yang kapasitas halamannya mencukupi dan tidak terkunci baca-saja.",
                        ),
                    };
                }
            }
        }
    }

    if !source.ndef_records.is_empty()
        && (has_target_tech(".Ndef") || has_target_tech(".NdefFormatable"))
    {
        match write_ndef_jni(env, tag, &source.ndef_records, &target_techs) {
            Ok(msg) => actions_done.push(msg),
            Err(detail) => {
                if actions_done.is_empty() {
                    return WorkbenchOutcome::Error {
                        title: String::from("Penulisan Rekaman NDEF Gagal"),
                        detail,
                        recovery_hint: String::from(
                            "Pastikan kartu tujuan mendukung format NDEF dan tidak terkunci tulis (read-only).",
                        ),
                    };
                }
            }
        }
    }

    if actions_done.is_empty() {
        return WorkbenchOutcome::Error {
            title: String::from("Tidak Ada Blok Data yang Dapat Ditulis"),
            detail: String::from(
                "Profil kartu sumber hanya memiliki identitas UID/ISO-DEP tanpa blok sektor MIFARE, halaman NTAG, atau rekaman NDEF yang cocok dengan kartu tujuan.",
            ),
            recovery_hint: String::from(
                "Untuk menyalin UID 4-byte saja ke kartu CUID kosong, pastikan kartu tujuan berjenis CUID MIFARE Classic atau gunakan emulasi HCE ponsel untuk pembaca ISO-DEP.",
            ),
        };
    }

    WorkbenchOutcome::WriteSuccess {
        target_uid,
        summary: actions_done.join(" "),
    }
}

fn write_mifare_classic_jni(
    env: &mut JNIEnv,
    tag: &JObject,
    source: &AccessCardProfile,
    dump: &MifareClassicDump,
    write_cuid_block0: bool,
) -> Result<String, String> {
    let mc_obj = env
        .call_static_method(
            "android/nfc/tech/MifareClassic",
            "get",
            "(Landroid/nfc/Tag;)Landroid/nfc/tech/MifareClassic;",
            &[JValue::Object(tag)],
        )
        .map_err(|e| format!("MifareClassic.get gagal: {}", e))?
        .l()
        .map_err(|e| format!("Objek MifareClassic tujuan tidak valid: {}", e))?;
    clear_jni_exception(env, "MifareClassic.get tujuan")?;

    if mc_obj.is_null() {
        return Err(String::from("Kartu tujuan gagal dibuka sebagai MifareClassic."));
    }

    let _ = env.call_method(&mc_obj, "connect", "()V", &[]);
    if let Err(e) = clear_jni_exception(env, "menghubungkan kartu tujuan") {
        safe_close_tech(env, &mc_obj);
        return Err(e);
    }

    let target_sectors = env
        .call_method(&mc_obj, "getSectorCount", "()I", &[])
        .and_then(|v| v.i())
        .unwrap_or(16);
    let _ = clear_jni_exception(env, "getSectorCount tujuan");

    let mut candidate_keys: Vec<[u8; 6]> = STANDARD_MIFARE_KEYS.to_vec();
    for s in &dump.sectors {
        if let Some(ka) = s.key_a {
            if !candidate_keys.contains(&ka) {
                candidate_keys.push(ka);
            }
        }
        if let Some(kb) = s.key_b {
            if !candidate_keys.contains(&kb) {
                candidate_keys.push(kb);
            }
        }
    }

    let mut written_blocks = 0usize;
    let mut cuid_block0_written = false;

    for sec_dump in &dump.sectors {
        let sec_idx = sec_dump.sector_index as i32;
        if sec_idx >= target_sectors || !sec_dump.authenticated || sec_dump.blocks.is_empty() {
            continue;
        }

        let mut authed = false;
        for key in &candidate_keys {
            let Ok(key_arr) = env.byte_array_from_slice(key) else {
                continue;
            };
            let key_obj = JObject::from(key_arr);
            let ok_a = env
                .call_method(
                    &mc_obj,
                    "authenticateSectorWithKeyA",
                    "(I[B)Z",
                    &[JValue::Int(sec_idx), JValue::Object(&key_obj)],
                )
                .and_then(|v| v.z())
                .unwrap_or(false);
            if clear_jni_exception(env, "autentikasi tulis Key A").is_err() {
                safe_close_tech(env, &mc_obj);
                return Err(format!("Kartu tujuan terlepas pada sektor {}.", sec_idx));
            }
            if ok_a {
                authed = true;
                break;
            }

            let ok_b = env
                .call_method(
                    &mc_obj,
                    "authenticateSectorWithKeyB",
                    "(I[B)Z",
                    &[JValue::Int(sec_idx), JValue::Object(&key_obj)],
                )
                .and_then(|v| v.z())
                .unwrap_or(false);
            if clear_jni_exception(env, "autentikasi tulis Key B").is_err() {
                safe_close_tech(env, &mc_obj);
                return Err(format!("Kartu tujuan terlepas pada sektor {}.", sec_idx));
            }
            if ok_b {
                authed = true;
                break;
            }
        }

        if !authed {
            continue;
        }

        let first_block = env
            .call_method(&mc_obj, "sectorToBlock", "(I)I", &[JValue::Int(sec_idx)])
            .and_then(|v| v.i())
            .unwrap_or(sec_idx * 4);
        let _ = clear_jni_exception(env, "sectorToBlock tujuan");

        let blk_total = sec_dump.blocks.len();
        for (offset, block_data) in sec_dump.blocks.iter().enumerate() {
            let abs_block = first_block + offset as i32;

            // Block 0 is manufacturer/UID block; only write if user selected CUID mode and BCC validates.
            if abs_block == 0 {
                if !write_cuid_block0 {
                    continue;
                }
                let safe_b0 = build_safe_cuid_block0(
                    &source.uid,
                    source.sak.unwrap_or(0x08),
                    source.atqa.unwrap_or([0x04, 0x00]),
                    Some(block_data),
                )?;
                let arr = env
                    .byte_array_from_slice(&safe_b0)
                    .map_err(|e| format!("Alokasi array Blok 0 gagal: {}", e))?;
                let obj = JObject::from(arr);
                let _ = env.call_method(
                    &mc_obj,
                    "writeBlock",
                    "(I[B)V",
                    &[JValue::Int(0), JValue::Object(&obj)],
                );
                if clear_jni_exception(env, "menulis Blok 0 CUID").is_err() {
                    safe_close_tech(env, &mc_obj);
                    return Err(String::from(
                        "Kartu tujuan menolak penulisan Blok 0. Kartu ini kemungkinan kartu MIFARE biasa (UID terkunci pabrik), bukan kartu CUID Gen2.",
                    ));
                }
                cuid_block0_written = true;
                written_blocks += 1;
                continue;
            }

            // Last block of each sector is the Sector Trailer; validate access bits strictly before writing.
            if offset + 1 == blk_total {
                if !validate_sector_trailer_access_bits(block_data) {
                    continue;
                }
            }

            let Ok(arr) = env.byte_array_from_slice(block_data) else {
                continue;
            };
            let obj = JObject::from(arr);
            let _ = env.call_method(
                &mc_obj,
                "writeBlock",
                "(I[B)V",
                &[JValue::Int(abs_block), JValue::Object(&obj)],
            );
            if clear_jni_exception(env, "writeBlock").is_ok() {
                written_blocks += 1;
            }
        }
    }

    safe_close_tech(env, &mc_obj);
    if written_blocks == 0 {
        return Err(String::from(
            "Tidak ada blok sektor yang berhasil ditulis (kunci kartu tujuan tidak cocok dengan kunci standar).",
        ));
    }
    Ok(format!(
        "{} blok MIFARE Classic ditulis{}.",
        written_blocks,
        if cuid_block0_written {
            " termasuk UID Blok 0 CUID (BCC terverifikasi)"
        } else {
            ""
        }
    ))
}

fn write_ultralight_pages_jni(
    env: &mut JNIEnv,
    tag: &JObject,
    dump: &UltralightDump,
) -> Result<String, String> {
    let ul_obj = env
        .call_static_method(
            "android/nfc/tech/MifareUltralight",
            "get",
            "(Landroid/nfc/Tag;)Landroid/nfc/tech/MifareUltralight;",
            &[JValue::Object(tag)],
        )
        .map_err(|e| format!("MifareUltralight.get gagal: {}", e))?
        .l()
        .map_err(|e| format!("Objek Ultralight tidak valid: {}", e))?;
    clear_jni_exception(env, "MifareUltralight.get tulis")?;

    let _ = env.call_method(&ul_obj, "connect", "()V", &[]);
    if let Err(e) = clear_jni_exception(env, "Ultralight.connect tulis") {
        safe_close_tech(env, &ul_obj);
        return Err(e);
    }

    // Pages 0..3 hold UID/lock bytes and trailing 4..5 pages hold config/password on NTAG21x; write user payload pages safely.
    let end_page = dump.pages.len().saturating_sub(4).max(4);
    let mut written = 0usize;

    for page_idx in 4..end_page.min(dump.pages.len()) {
        let Ok(arr) = env.byte_array_from_slice(&dump.pages[page_idx]) else {
            continue;
        };
        let obj = JObject::from(arr);
        let _ = env.call_method(
            &ul_obj,
            "writePage",
            "(I[B)V",
            &[JValue::Int(page_idx as i32), JValue::Object(&obj)],
        );
        if clear_jni_exception(env, "Ultralight.writePage").is_err() {
            break;
        }
        written += 1;
    }

    safe_close_tech(env, &ul_obj);
    if written == 0 {
        return Err(String::from("Gagal menulis halaman pengguna Ultralight/NTAG."));
    }
    Ok(format!("{} halaman Ultralight/NTAG berhasil disalin.", written))
}

fn write_ndef_jni(
    env: &mut JNIEnv,
    tag: &JObject,
    records: &[crate::core::ndef::NdefRecordData],
    target_techs: &[String],
) -> Result<String, String> {
    let raw_ndef = encode_ndef_message(records);
    let byte_arr = env
        .byte_array_from_slice(&raw_ndef)
        .map_err(|e| format!("Gagal membuat byte array NDEF: {}", e))?;
    let byte_obj = JObject::from(byte_arr);
    let ndef_msg = env
        .new_object(
            "android/nfc/NdefMessage",
            "([B)V",
            &[JValue::Object(&byte_obj)],
        )
        .map_err(|e| format!("Gagal menyusun NdefMessage: {}", e))?;
    clear_jni_exception(env, "konstruktor NdefMessage")?;

    let has_ndef = target_techs.iter().any(|t| t.ends_with(".Ndef"));
    if has_ndef {
        let ndef_obj = env
            .call_static_method(
                "android/nfc/tech/Ndef",
                "get",
                "(Landroid/nfc/Tag;)Landroid/nfc/tech/Ndef;",
                &[JValue::Object(tag)],
            )
            .map_err(|e| format!("Ndef.get gagal: {}", e))?
            .l()
            .map_err(|e| format!("Objek Ndef tidak valid: {}", e))?;
        clear_jni_exception(env, "Ndef.get")?;

        if !ndef_obj.is_null() {
            let _ = env.call_method(&ndef_obj, "connect", "()V", &[]);
            if let Err(e) = clear_jni_exception(env, "Ndef.connect") {
                safe_close_tech(env, &ndef_obj);
                return Err(e);
            }
            let writable = env
                .call_method(&ndef_obj, "isWritable", "()Z", &[])
                .and_then(|v| v.z())
                .unwrap_or(false);
            let _ = clear_jni_exception(env, "Ndef.isWritable");
            if !writable {
                safe_close_tech(env, &ndef_obj);
                return Err(String::from("Kartu tujuan terkunci baca-saja (read-only)."));
            }
            let _ = env.call_method(
                &ndef_obj,
                "writeNdefMessage",
                "(Landroid/nfc/NdefMessage;)V",
                &[JValue::Object(&ndef_msg)],
            );
            let res = clear_jni_exception(env, "Ndef.writeNdefMessage");
            safe_close_tech(env, &ndef_obj);
            res?;
            return Ok(format!("{} rekaman NDEF ditulis.", records.len()));
        }
    }

    let fmt_obj = env
        .call_static_method(
            "android/nfc/tech/NdefFormatable",
            "get",
            "(Landroid/nfc/Tag;)Landroid/nfc/tech/NdefFormatable;",
            &[JValue::Object(tag)],
        )
        .map_err(|e| format!("NdefFormatable.get gagal: {}", e))?
        .l()
        .map_err(|e| format!("Objek NdefFormatable tidak valid: {}", e))?;
    clear_jni_exception(env, "NdefFormatable.get")?;

    if fmt_obj.is_null() {
        return Err(String::from("Kartu tujuan tidak mendukung Ndef maupun NdefFormatable."));
    }
    let _ = env.call_method(&fmt_obj, "connect", "()V", &[]);
    if let Err(e) = clear_jni_exception(env, "NdefFormatable.connect") {
        safe_close_tech(env, &fmt_obj);
        return Err(e);
    }
    let _ = env.call_method(
        &fmt_obj,
        "format",
        "(Landroid/nfc/NdefMessage;)V",
        &[JValue::Object(&ndef_msg)],
    );
    let res = clear_jni_exception(env, "NdefFormatable.format");
    safe_close_tech(env, &fmt_obj);
    res?;
    Ok(format!(
        "Kartu kosong diformat ke NDEF dan {} rekaman ditulis.",
        records.len()
    ))
}
