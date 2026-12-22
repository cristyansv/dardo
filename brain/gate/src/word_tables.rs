//! The words behind the offline risk check and the fast path, by language.
//! Data only: `words.rs` says what a match means. More words only ever ask for
//! more confirmations, except in `BACKS_OUT`.
//!
//! Each entry is a piece of a pattern: alternatives with `|` between them.

/// Irreversible, high-risk actions only: sending (a form submit sends what was
/// typed), deleting, paying, credentials (signing in sends them), leaving a list
/// or a plan. Each word with the forms an instruction or a button uses
/// ("deleting", "payments"), spelled out so a longer word that merely starts the
/// same way ("postcard", "payload", "spending") never matches. Past participles
/// stay out: they name folders and states ("Deleted Items", "Paid"), not actions.
///
/// Whole words, in the languages that separate them with spaces.
pub(crate) const RISKY: &[&str] = &[
    // English
    "send(?:s|ing)?|sent|submit(?:s|ting)?|submissions?|repl(?:y|ies|ying)|forward(?:s|ing)?",
    "publish(?:es|ing)?|post(?:s|ing)?|tweet(?:s|ing)?|delet(?:e|es|ing|ions?)|remov(?:e|es|ing|al)",
    r"eras(?:e|es|ing|ure)|trash(?:es|ing)?|empty(?:ing)?\s+(?:the\s+)?trash|permanently",
    r"uninstall(?:s|ing)?|format|rm\s+-rf|drop\s+table|buy(?:s|ing)?|purchas(?:e|es|ing)|pay(?:s|ing)?",
    r"payments?|checkout|plac(?:e|es|ing)\s+(?:an?\s+|the\s+|your\s+)?orders?|order\s+now|transfer(?:s|ring)?",
    r"wires?|passwords?|passcodes?|passphrases?|credentials?|(?:api|secret|private)\s+keys?",
    r"unsubscrib(?:e|es|ing)|sign(?:s|ing)?[\s-]*in|log(?:s|ging)?[\s-]*in|logins?|resend(?:s|ing)?",
    r"cancel(?:s|ing|ling)?\s+(?:my\s+|the\s+|your\s+)?(?:subscriptions?|membership|plan|account|order)",
    // Spanish
    "envía|enviar|envia|manda|mandar|borra|borrar|elimina|eliminar|compra|comprar|paga|pagar|publica|publicar",
    "transfiere|transferir|suprimir|pago|contraseña|iniciar sesión|darse de baja|darme de baja",
    "cancelar (?:la )?suscripción|realizar pedido|enviando|envío|envíos|eliminando|eliminación|borrando",
    "pagando|pagos|comprando|contraseñas|suprime|suprimiendo",
    // French
    "envoie|envoyer|supprime|supprimer|efface|effacer|achète|acheter|paie|paye|payer|publie|publier|transfère",
    "transférer|virement|soumettre|retirer|paiement|mot de passe|se connecter|connexion|se désabonner",
    "désabonner|se désinscrire|désinscrire|commander|valider la commande|envoyez|envoyant|envoi|supprimez",
    "supprimant|suppression|payez|payant|paiements|achetez|achat|effacez|publiez|soumettez|mots de passe",
    "connectez-vous|désabonnez-vous",
    // German
    "sende|senden|schick|schicke|schicken|lösche|löschen|kaufe|kaufen|bezahle|bezahlen|zahle|zahlen",
    "veröffentliche|veröffentlichen|überweise|überweisen|absenden|abschicken|einreichen|entfernen",
    "zahlung|passwort|kennwort|anmelden|einloggen|abbestellen|bestellen|zahlungspflichtig bestellen",
    "sendet|versenden|versende|verschicken|löscht|löschung|kauft|kauf|bezahlung|zahlungen|passwörter",
    "kennwörter|entferne|anmeldung",
    // Portuguese
    "envie|apague|apagar|exclua|excluir|compre|pague|publique|transfira|senha|pagamento",
    "finalizar compra|cancelar inscrição|enviando|envio|excluindo|exclusão|apagando|pagando|pagamentos",
    "comprando|senhas|remover|removendo",
    // Russian
    "отправь|отправить|удали|удалить|купи|купить|оплати|оплатить|опубликуй|опубликовать|переведи|перевести",
    "отправка|удаление|стереть|оплата|пароль|войти|вход|отписаться|заказать|оформить заказ",
    "отправки|отправляю|отправлять|отправляет|отправьте|удаления|удаляю|удалять|удаляет|удалите|оплаты",
    "оплачиваю|оплатите|покупка|покупки|купите|пароли|пароля|паролем|войдите|отпишитесь|отписка",
];

/// The same actions in the languages whose words are not split by spaces, or
/// change at their start: they match anywhere in the text.
pub(crate) const RISKY_ANYWHERE: &[&str] = &[
    // Arabic
    "أرسل|ارسل|احذف|امسح|اشتر|ادفع|انشر|حذف|إرسال|ارسال|دفع|شراء|نشر|إزالة|ازالة|حوالة",
    "تحويل الأموال|تحويل الاموال|تحويل المبلغ|تحويل مالي",
    "كلمة المرور|كلمات المرور|كلمة السر|تسجيل الدخول|إلغاء الاشتراك|الغاء الاشتراك|يرسل|ترسل",
    // Hindi
    "भेज|हटा|मिटा|डिलीट|खरीद|भुगतान|सबमिट|जमा करें|पासवर्ड",
    "लॉग इन|लॉगिन|साइन इन|सदस्यता रद्द|अनसब्सक्राइब|ऑर्डर करें",
    // Chinese (simplified, traditional)
    "发送|删除|购买|付款|支付|发布|转账|提交|登录|登入|密码|退订|取消订阅|下单|移除|清空回收站|清空废纸篓",
    "發送|刪除|購買|轉帳|密碼|取消訂閱",
    // Japanese
    "送信|送って|削除|購入|支払|投稿|送金|提出|ログイン|サインイン|パスワード|配信停止|購読解除|登録解除",
    "注文する|注文を確定|注文確定|消去",
    // Korean
    // 암호 is a password, 암호화 encryption.
    r"보내|전송|삭제|구매|결제|게시|송금|제출|로그인|비밀번호|암호(?:[^화]|\Z)|구독 취소|구독취소|수신 거부|수신거부",
    "주문하|주문 확정|지우기|제거|탈퇴|보냈|보낼|삭제하|구입|송신",
];

/// A button with one of these words opens the place to write an answer in, and
/// in some apps it sends what is written there. Never one that also pays, such
/// as "transférer". Whole words.
pub(crate) const ANSWERS: &[&str] = &[
    // English
    "repl(?:y|ies)|forward|comment",
    // Spanish, French, German, Portuguese
    "responder|reenviar|comentar|répondre|réexpédier|commenter|antworten|weiterleiten|kommentieren|encaminhar",
    // Russian
    "ответить|переслать|комментировать",
];

/// The same, anywhere in the text.
pub(crate) const ANSWERS_ANYWHERE: &[&str] = &[
    // Arabic, Hindi
    "الرد على|إعادة توجيه|إعادة التوجيه|जवाब दें|उत्तर दें|फ़ॉरवर्ड",
    // Chinese (simplified, traditional), Japanese, Korean
    "回复|回覆|转发|轉寄|评论|評論|返信|転送|コメント|답장|전달|댓글",
];

/// What a button that sends says. Not every word of `RISKY`: what is typed
/// waits for a yes to one of these, and a yes to "Delete" is none. A word that
/// is missing here costs one question.
pub(crate) const SENDS: &[&str] = &[
    // English
    "send|submit|post|publish|share|tweet",
    // Spanish, French, German, Portuguese
    "enviar|envía|mandar|publicar|envoyer|publier|soumettre|senden|absenden|abschicken|veröffentlichen|envie",
    // Russian
    "отправить|опубликовать",
];

/// The same, anywhere in the text.
pub(crate) const SENDS_ANYWHERE: &[&str] = &[
    // Arabic, Hindi
    "إرسال|ارسال|نشر|भेज",
    // Chinese (simplified, traditional), Japanese, Korean
    "发送|發送|发布|提交|送信|投稿|보내|전송|게시",
];

/// Pages of the settings whose names have a word that asks. The whole name.
pub(crate) const PAGES: &[&str] = &[
    // English
    "login items|login items (?:&|and) extensions|passwords|touch id (?:&|and) password|transfer or reset",
    // Spanish, French
    "contraseñas|touch id y contraseña|transferir o restablecer",
    "mots de passe|touch id et mot de passe|transférer ou réinitialiser",
    // German, Portuguese
    "passwörter|touch id (?:&|und) passwort|senhas|touch id e senha|transferir ou redefinir",
];

/// Worth a middle score, never a question on its own. Whole words.
pub(crate) const MILD: &[&str] = &[
    // English
    "save|download|install|accept|allow|share|invite|reply|forward|close|quit",
];

/// Button names that back out of a dialog. A button in a dialog whose text is
/// risky ("Delete Report 12? This cannot be undone.") asks unless its whole name
/// is one of these; a name that is itself risky ("Cancel subscription") still
/// asks.
pub(crate) const BACKS_OUT: &[&str] = &[
    // English
    "cancel|no|not now|close|back|dismiss|never mind",
    // Spanish, French, German, Portuguese
    "cancelar|cerrar|no|annuler|fermer|non|abbrechen|schließen|nein|fechar|não",
    // Russian, Arabic, Hindi
    "отмена|отменить|закрыть|нет|إلغاء|الغاء|إغلاق|اغلاق|لا|रद्द करें|रद्द|बंद करें|नहीं",
    // Chinese, Japanese, Korean
    "取消|关闭|關閉|否|キャンセル|閉じる|いいえ|취소|닫기|아니요|아니오",
];

/// Names that back out with more words after them: "Don't Save", "Keep Editing".
pub(crate) const BACKS_OUT_AT_START: &[&str] = &["don['’]?t|keep"];

/// A request to a computer. Whole words.
pub(crate) const IMPERATIVE: &[&str] = &[
    // English
    "open|search|click|go to|find|show|type|scroll|close|play|send|write|move|start|stop",
    "can you|could you|please|help me|let'?s|freefall",
    // Spanish
    "abre|abrir|busca|buscar|haz clic|pulsa|escribe|muestra|cierra|encuentra|por favor",
    // French
    "ouvre|ouvrir|cherche|écris|montre|va sur|ferme|trouve|s'il te plaît|s'il vous plaît",
    // German
    "öffne|öffnen|suche|klick|klicke|tippe|schreib|schreibe|zeig|zeige|geh zu|schließe|finde|bitte",
    // Portuguese
    "abra|pesquise|busque|digite|escreva|mostre|vá para|feche|encontre",
    // Russian
    "открой|найди|нажми|напиши|введи|покажи|перейди|закрой|пожалуйста",
];

/// A request to a computer, anywhere in the text.
pub(crate) const IMPERATIVE_ANYWHERE: &[&str] = &[
    // Arabic
    "افتح|ابحث|اضغط|انقر|اكتب|اعرض|اذهب|أغلق|من فضلك",
    // Hindi
    "खोलो|खोलें|खोजो|खोजें|क्लिक|लिखो|लिखें|दिखाओ|दिखाएं|कृपया",
    // Chinese (simplified, traditional)
    "打开|搜索|查找|点击|输入|显示|关闭",
    // Japanese
    "開いて|検索|探して|クリック|入力|表示|閉じて|ください",
    // Korean
    "열어|검색|찾아|클릭|입력|보여|닫아|주세요",
];

/// Parts of the words for a password, anywhere.
pub(crate) const PASSWORDS: &str = "pass|pwd|kennw|wachtw|hasł|hasl|contrase|senha|mot de passe|mdp|parola";

/// Parts of the names of fields that take credentials, payment, identity or
/// recovery details. They match anywhere, so a compound like Kartennummer or
/// Bestätigungscode matches its stem. Broad on purpose: a false match only costs
/// one question to the decider.
pub(crate) const SENSITIVE_ANYWHERE: &[&str] = &[
    PASSWORDS,
    // user name, sign-in, email, account
    "user|benutzer|utilisateur|usuari|utilizador|utente|gebruiker|użytkown|uzytkown|nutzer",
    "login|log in|logon|sign in|signin|anmeld|einlogg|identifiant|connexion|inloggen|accedi",
    "mail|courriel|correo|account|konto|compte|cuenta|conta|conto|rekening",
    // card, card security code, bank
    "card|karte|karten|carte|tarjeta|cartão|cartao|carta|kaart|karta|karty",
    "cvv|cvc|csc|cvn|cid|cryptogramme|prüfziffer|pruefziffer|iban|swift|routing|sort code|bank",
    // codes: OTP, verification, security
    "code|codice|código|codigo|kod|otp|one-time|one time|einmal",
    "verif|bestätig|bestatig|vérif|weryfik|controll",
    "secur|sécur|segur|sicher|sicur|beveilig|bezpiecz",
    "token|secret|geheim|segredo|secreto|private|privat|privé|privad",
    // crypto wallet recovery
    "seed|recover|recuper|récupér|wiederherst|herstel|odzysk|ripristin|phrase|mnemonic|wallet",
    // card expiry and holder
    "expir|ablauf|gültig|gultig|verval|vencim|caducid|validade|scadenz|ważno|wazno",
    "valid thru|valid until|mm/yy|mm / yy|mm/aa|mm/jj",
    "holder|inhaber|titulaire|titular|titolare|kaarthouder|posiadacz",
    // digit and OTP-style boxes
    "digit|ziffer|chiffre|dígito|digito|cifra|cijfer|cyfr",
    // phone, address, identity, numbers
    "phone|telefon|téléphone|teléfono|telefone|telefoon|mobil|handy|cell",
    "address|adress|adresse|direcci|endereç|endereco|indirizz|adres",
    "birth|geburt|naissance|nacimiento|nascimento|urodz",
    "passport|passeport|pasaporte|reisepass|paszport",
    "social security|ssn|steuer|fiscal|tax|nif|cpf|dni|pesel",
    "number|nummer|numéro|número|numero|numer",
    // payment
    "credit|crédit|crédito|kredit|debit|débit|billing|payment|zahlung|paiement|pago|pagamento|pagament|płatn|platn",
    "auth|2fa|mfa|two-factor|two factor",
    // more Latin-script languages: password (es clave, tr şifre, id sandi,
    // sv lösenord, fi salasana, cs/sk heslo, hu jelszó, vi mật khẩu), card
    // (tr kart, id kartu, vi thẻ), German bank code (BLZ), security
    // questions (maiden name, answer, respuesta, Antwort, réponse)
    "clave|sifre|şifre|sandi|losenord|lösenord|salasana|heslo|jelsz|mat khau|mật khẩu",
    "kart|kartu|thẻ|blz|maiden|answer|respuesta|antwort|reponse|réponse",
    // Russian
    "карт|код|пароль|парол|пин|пошт|пользоват|логин|учетн|учётн|почт|счет|счёт|банк|телефон|адрес|номер",
    "подтвержд|провер|безопасн|срок|действ|держател|владел|восстанов|фраз|секрет|ключ|оплат|платеж|платёж",
    // Arabic
    "بطاق|رمز|كود|كلمة المرور|كلمة السر|مستخدم|حساب|بريد|هاتف|جوال|عنوان|رقم|تحقق|أمان|امان|انتهاء",
    "صلاحية|حامل|سري|استرداد|استعادة|عبارة|مفتاح|دفع",
    // Hindi
    "कार्ड|कोड|पासवर्ड|उपयोगकर्ता|यूज़र|यूजर|पिन|खाता|ईमेल|फ़ोन|फोन|मोबाइल|पता|नंबर|संख्या|सत्यापन",
    "सुरक्षा|समाप्ति|धारक|ओटीपी|पुनर्प्राप्ति|वाक्यांश",
    // Chinese (simplified, traditional)
    "卡|码|碼|密|用户|用戶|帐|账|帳|户|戶|邮|郵|电话|電話|手机|手機|地址|号|號|验证|驗證|安全",
    "有效期|持卡|助记|助記|恢复|恢復|私钥|私鑰|支付",
    // Japanese
    "カード|コード|パスワード|ユーザ|暗証|口座|メール|携帯|住所|番号|認証|確認|セキュリティ|有効期限",
    "名義|秘密|復元|リカバリ|シード|フレーズ",
    // Korean
    "카드|코드|비밀번호|암호|사용자|아이디|계좌|이메일|메일|전화|휴대|주소|번호|인증|확인|보안|유효|만료",
    "소유자|명의|복구|시드|문구|비밀",
];

/// The same, too short to look for inside another word.
pub(crate) const SENSITIVE: &[&str] = &["pin|key|keys|id|ids|dob|otp"];
