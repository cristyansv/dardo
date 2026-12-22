//! The words behind the offline risk check and the fast path, by language.
//! Data only: `words.rs` says what a match means. More words only ever ask for
//! more confirmations, except in `BACKS_OUT`.
//!
//! Each entry is a piece of a pattern: alternatives with `|` between them.

use crate::effect::Effect;

/// Words for one effect.
pub(crate) struct Risky {
    pub effect: Effect,
    /// Whole words, in the languages that separate them with spaces.
    pub whole: &'static [&'static str],
    /// Anywhere in the text, in the languages whose words are not split by
    /// spaces, or change at their start.
    pub anywhere: &'static [&'static str],
}

/// Irreversible, high-risk actions only. Each word with the forms an
/// instruction or a button uses ("deleting", "payments"), spelled out so a
/// longer word that merely starts the same way ("postcard", "payload",
/// "spending") never matches. Past participles stay out: they name folders and
/// states ("Deleted Items", "Paid"), not actions.
pub(crate) const RISKY: &[Risky] = &[
    Risky {
        // A form submit sends what was typed.
        effect: Effect::Sends,
        whole: &[
            // English
            "send(?:s|ing)?|sent|submit(?:s|ting)?|submissions?|repl(?:y|ies|ying)|forward(?:s|ing)?",
            "publish(?:es|ing)?|post(?:s|ing)?|tweet(?:s|ing)?|resend(?:s|ing)?",
            // Spanish
            "envía|enviar|envia|manda|mandar|publica|publicar|enviando|envío|envíos",
            // French
            "envoie|envoyer|publie|publier|soumettre|envoyez|envoyant|envoi|publiez|soumettez",
            // German
            "sende|senden|schick|schicke|schicken|veröffentliche|veröffentlichen|absenden|abschicken|einreichen",
            "sendet|versenden|versende|verschicken",
            // Portuguese
            "envie|publique|enviando|envio",
            // Russian
            "отправь|отправить|опубликуй|опубликовать|отправка|отправки|отправляю|отправлять|отправляет|отправьте",
        ],
        anywhere: &[
            // Arabic, Hindi
            "أرسل|ارسل|انشر|إرسال|ارسال|نشر|يرسل|ترسل|भेज|सबमिट|जमा करें",
            // Chinese (simplified, traditional), Japanese
            "发送|发布|提交|發送|送信|送って|投稿|提出",
            // Korean
            "보내|전송|게시|제출|보냈|보낼|송신",
        ],
    },
    Risky {
        effect: Effect::Deletes,
        whole: &[
            // English
            "delet(?:e|es|ing|ions?)|remov(?:e|es|ing|al)|eras(?:e|es|ing|ure)|trash(?:es|ing)?",
            r"empty(?:ing)?\s+(?:the\s+)?trash|permanently|uninstall(?:s|ing)?|format|rm\s+-rf|drop\s+table",
            // Spanish
            "borra|borrar|elimina|eliminar|suprimir|eliminando|eliminación|borrando|suprime|suprimiendo",
            // French
            "supprime|supprimer|efface|effacer|retirer|supprimez|supprimant|suppression|effacez",
            // German
            "lösche|löschen|entfernen|löscht|löschung|entferne",
            // Portuguese
            "apague|apagar|exclua|excluir|excluindo|exclusão|apagando|remover|removendo",
            // Russian
            "удали|удалить|удаление|стереть|удаления|удаляю|удалять|удаляет|удалите",
        ],
        anywhere: &[
            // Arabic, Hindi
            "احذف|امسح|حذف|إزالة|ازالة|हटा|मिटा|डिलीट",
            // Chinese (simplified, traditional), Japanese
            "删除|移除|清空回收站|清空废纸篓|刪除|削除|消去",
            // Korean
            "삭제|지우기|제거|삭제하",
        ],
    },
    Risky {
        effect: Effect::Pays,
        whole: &[
            // English
            r"buy(?:s|ing)?|purchas(?:e|es|ing)|pay(?:s|ing)?|payments?|checkout|transfer(?:s|ring)?|wires?",
            r"plac(?:e|es|ing)\s+(?:an?\s+|the\s+|your\s+)?orders?|order\s+now",
            // Spanish
            "compra|comprar|paga|pagar|transfiere|transferir|pago|realizar pedido|pagando|pagos|comprando",
            // French
            "achète|acheter|paie|paye|payer|transfère|transférer|virement|paiement|commander|valider la commande",
            "payez|payant|paiements|achetez|achat",
            // German
            "kaufe|kaufen|bezahle|bezahlen|zahle|zahlen|überweise|überweisen|zahlung|bestellen",
            "zahlungspflichtig bestellen|kauft|kauf|bezahlung|zahlungen",
            // Portuguese
            "compre|pague|transfira|pagamento|finalizar compra|pagando|pagamentos|comprando",
            // Russian
            "купи|купить|оплати|оплатить|переведи|перевести|оплата|заказать|оформить заказ|оплаты|оплачиваю",
            "оплатите|покупка|покупки|купите",
        ],
        anywhere: &[
            // Arabic
            "اشتر|ادفع|دفع|شراء|حوالة|تحويل الأموال|تحويل الاموال|تحويل المبلغ|تحويل مالي",
            // Hindi
            "खरीद|भुगतान|ऑर्डर करें",
            // Chinese (simplified, traditional), Japanese
            "购买|付款|支付|转账|下单|購買|轉帳|購入|支払|送金|注文する|注文を確定|注文確定",
            // Korean
            "구매|결제|송금|주문하|주문 확정|구입",
        ],
    },
    Risky {
        effect: Effect::SignsIn,
        whole: &[
            // English
            "passwords?|passcodes?|passphrases?|credentials?",
            r"(?:api|secret|private)\s+keys?",
            r"sign(?:s|ing)?[\s-]*in|log(?:s|ging)?[\s-]*in|logins?",
            // Spanish, French
            "contraseña|iniciar sesión|contraseñas|mot de passe|se connecter|connexion|mots de passe|connectez-vous",
            // German, Portuguese
            "passwort|kennwort|anmelden|einloggen|passwörter|kennwörter|anmeldung|senha|senhas",
            // Russian
            "пароль|войти|вход|пароли|пароля|паролем|войдите",
        ],
        anywhere: &[
            // Arabic, Hindi
            "كلمة المرور|كلمات المرور|كلمة السر|تسجيل الدخول|पासवर्ड|लॉग इन|लॉगिन|साइन इन",
            // Chinese (simplified, traditional), Japanese
            "登录|登入|密码|密碼|ログイン|サインイン|パスワード",
            // Korean
            // 암호 is a password, 암호화 encryption.
            r"로그인|비밀번호|암호(?:[^화]|\Z)",
        ],
    },
    Risky {
        effect: Effect::Leaves,
        whole: &[
            // English
            r"unsubscrib(?:e|es|ing)",
            r"cancel(?:s|ing|ling)?\s+(?:my\s+|the\s+|your\s+)?(?:subscriptions?|membership|plan|account|order)",
            // Spanish
            "darse de baja|darme de baja|cancelar (?:la )?suscripción",
            // French
            "se désabonner|désabonner|se désinscrire|désinscrire|désabonnez-vous",
            // German, Portuguese, Russian
            "abbestellen|cancelar inscrição|отписаться|отпишитесь|отписка",
        ],
        anywhere: &[
            // Arabic, Hindi
            "إلغاء الاشتراك|الغاء الاشتراك|सदस्यता रद्द|अनसब्सक्राइब",
            // Chinese (simplified, traditional), Japanese
            "退订|取消订阅|取消訂閱|配信停止|購読解除|登録解除",
            // Korean
            "구독 취소|구독취소|수신 거부|수신거부|탈퇴",
        ],
    },
];

/// Money moves by these, too, and not only with an amount. Whole words.
pub(crate) const MOVES_MONEY: &[&str] = &[
    // English, Spanish
    "donat(?:e|es|ing)|withdraw(?:s|ing)?|deposit(?:s|ing)?|invest(?:s|ing)?|top[ -]?up|sell(?:s|ing)?|bid(?:s|ding)?",
    "donar|dona|depositar|invertir|vender|pujar|recargar saldo",
    // French, German, Portuguese, Russian
    "faire un don|vendre|spenden|einzahlen|auszahlen|verkaufen|doar|пожертвовать|продать",
];

/// What goes out when a button with an amount or one of these on it sends or
/// agrees. Whole words.
pub(crate) const MONEY: &[&str] = &[
    // English, Spanish
    "money|cash|funds|bitcoins?|crypto|usdt|usdc|paypal|venmo|zelle",
    "dinero|efectivo|fondos|bizums?|transferencias?",
    // French, German, Portuguese, Russian
    "argent|virements?|geld|überweisung|überweisungen|dinheiro|transferências?|pix|деньги|средства|перевод",
];

/// The same, anywhere in the text: Arabic, Hindi, Chinese, Japanese, Korean.
pub(crate) const MONEY_ANYWHERE: &[&str] = &["نقود|أموال|اموال|पैसे|पैसा|रुपये|钱|錢|红包|お金|돈을"];

/// They follow an amount. Whole words.
pub(crate) const CURRENCIES: &str = "euros?|eur|dollars?|usd|bucks|pounds?|gbp|quid|cents?|francs?|chf|btc|eth|\
     d[oó]lar(?:es)?|libras|pesos?|c[eé]ntimos?|centavos?|reais|pavos|рублей|рубля|руб";

/// They stand before or after one. The inside of a class.
pub(crate) const CURRENCY_SIGNS: &str = "€$£¥₹₽₩₺₿元円원";

/// The name of a button that agrees to what is on the page starts like this.
/// Where that is about money, it pays: "Confirm". Whole words.
pub(crate) const AGREES: &[&str] = &[
    // English, Spanish
    "confirm(?:s|ing)?|accept|agree|approve|authori[sz]e|sign|finish|done|ok|okay|yes",
    "confirmar?|confirmo|aceptar?|acepto|aprobar|autorizar|firmar|finalizar|realizar|terminar|hecho|hacer|sí",
    // French, German, Portuguese, Russian
    "confirmer|valider|accepter|signer|autoriser|oui|bestätigen|akzeptieren|freigeben|ja|aprovar|assinar|concluir|sim",
    "подтвердить|принять|подписать|да",
    // Arabic, Hindi, Chinese, Japanese, Korean
    "تأكيد|تاكيد|موافق|पुष्टि करें|确认|確認|確定|同意|確定する|확인|동의",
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

/// What people say when they want it, in small letters without accents:
/// English and Spanish. A word that is missing here costs one question. Verbs
/// only: "my last post" asks for nothing. `asked_for.rs` says what stands for
/// `{it}` and the like.
pub(crate) const REQUESTS: &[(Effect, &[&str])] = &[
    (
        Effect::Sends,
        &[
            "(?:re)?send(?:ing)?|submit(?:ting)?|repl(?:y|ying)|respond(?:ing)?|publish(?:ing)?|forward(?:ing)?|invite",
            "(?:tell|ask|answer|write back|write to|let|remind) {someone}",
            "{first}(?:text|message|e-?mail|mail|post|tweet|share|comment)",
            "(?:re)?envi(?:a|as|e|es|ar|ad|amos){it}|mand(?:a|as|e|es|ar|ad|amos){it}",
            "public(?:a|as|ar|ad){it}|publiqu(?:e|es){it}|compart(?:e|es|ir|id|as?){it}",
            "respond(?:e|es|er|ed|as){them}|contest(?:a|as|e|es|ar|ad){them}|coment(?:a|ar){it}|invit(?:a|ar|es){it}",
            "(?:di|decir|digas?){to_them}|(?:escrib(?:e|es|ir)|pregunt(?:a|ar)|avis(?:a|ar)|pid(?:e|es)|pedir){to_them}",
            "(?:recuerda|recordar|confirma|confirmar|agradece|agradecer|pasa|pasar){to_them}",
            "(?:cuent(?:a|e)|contar|expli(?:ca|car|que)|propon|proponer|suger(?:ir)|sugiere|ofrece|desea|felicita|saluda){to_them}",
            "(?:escrib(?:e|es|ir)|pregunt(?:a|ar)|avis(?:a|ar)|pid(?:e|es)|pedir) al? {someone}",
        ],
    ),
    (
        Effect::Deletes,
        &[
            "delet(?:e|ing)|remov(?:e|ing)|eras(?:e|ing)|discard|uninstall(?:ing)?|get rid of",
            r"throw(?: \w+){0,3} away",
            "{first}trash|(?:to|in|into) the (?:trash|bin)|empty the (?:trash|bin)",
            "borr(?:a|as|e|es|ar|ad){it}|elimin(?:a|as|e|es|ar|ad){it}|quit(?:a|as|es|ar|ad){it}",
            "suprim(?:e|es|ir|as?){it}|descart(?:a|ar|es?){it}|tir(?:a|ar){it}|desinstal(?:a|ar|es?){it}",
            "(?:a|en) la papelera|vaci(?:a|ar|es?) la papelera",
        ],
    ),
    (
        Effect::Pays,
        &[
            "pay(?:ing)?|buy(?:ing)?|purchase|{first}order|transfer|check ?out|donate|invest|withdraw|top up|{first}sell",
            "pag(?:a|ar|ues?){it}|compr(?:a|ar|es?){it}|transf(?:iere|erir|ieras?){it}|{first}vend(?:e|er|as?){it}",
            "don(?:a|ar|es){it}|inv(?:ierte|ertir|iertas?){it}|recarg(?:a|ar|ues?){it} (?:el )?saldo",
        ],
    ),
    (
        Effect::SignsIn,
        &[
            "(?:log|sign)(?:ging|ing)?[ -]?(?:me |us )?in(?:to)?|password|passcode|passphrase|credentials",
            "inici(?:a|ar|es?) (?:la )?sesion|entr(?:a|ar|es?) (?:en|a)|acced(?:e|er|as?) a|contrasena|clave",
            // The code that a page has sent them, and "put it in".
            "(?:verification|confirmation|one[- ]time|log-?in|sign-?in|access|sms|2fa) codes?",
            "(?:enter|type in|put in|paste|use) (?:the|that|this) code|the code (?:they|from my|i (?:got|get|received))",
            "put (?:it|them|that|this) (?:in|there)|(?:enter|paste) (?:it|them)(?: in| there)?|type (?:it|them) in",
            "codigo de (?:verificacion|confirmacion|acceso|un solo uso)|codigo del? (?:correo|mail|sms|mensaje|movil)",
            r"codigo que (?:(?:me|te|nos) )?(?:ha|han|acaba|llega|llego|envi|mand)\w*",
            r"(?:met|pon|introdu[cz]|tecle|peg)\w* (?:el|ese|este) codigo",
            "(?:met(?:e|er|as)|pon(?:er|gas)?|introduc(?:e|ir)|tecle(?:a|ar)|peg(?:a|ar)|rellen(?:a|ar))\
             (?:me|te|se|nos)?l[oa]s?(?: (?:tu|ahi|aqui))?",
        ],
    ),
    (
        Effect::Leaves,
        &[
            r"unsubscribe|cancel (?:\w+ ){0,2}(?:subscription|membership|plan|account|order|trial)",
            "(?:da|dar|des){me} de baja|desuscrib(?:e|ir|as?){me}",
            r"(?:cancel|anul)(?:a|ar|es?) (?:\w+ ){0,2}(?:suscripcion|cuenta|plan|pedido|reserva)",
        ],
    ),
    (
        Effect::Closes,
        &["clos(?:e|ing)|quit(?:ting)?|exit|cierr(?:a|as|e|es){it}|cerr(?:ar|ad){it}|sal(?:ir|gas?)? del?"],
    ),
];

/// What a model asks whether it should do it: "¿Lo envío?". In English these are
/// the words of [`REQUESTS`].
pub(crate) const OFFERS: &[(Effect, &str)] = &[
    (Effect::Sends, "{envio}|reenvio|respondo|comparto|escribo|aviso|invito"),
    (
        Effect::Deletes,
        "borro|elimino|quito|suprimo|descarto|tiro|vacio|desinstalo",
    ),
    (Effect::SignsIn, "inicio sesion|entro|accedo"),
    (Effect::Leaves, "cancelo|doy de baja|abandono"),
    (Effect::Closes, "cierro|salgo"),
];

/// It is money that goes out when money comes next: "send Marta 20 euros".
pub(crate) const GIVES: &[&str] = &[
    "send(?:ing)?|giv(?:e|ing)|wire|lend|tip",
    "(?:re)?envi(?:a|as|e|es|ar|ad|amos){it}|mand(?:a|as|e|es|ar|ad|amos){it}|haz{it}|hacer{it}|prest(?:a|ar|es?){it}",
    "pas(?:a|ar|es?){to_them}|d(?:a|ar|es?){to_them}|devuelv(?:e|es|as?){it}|devolver{it}|ingres(?:a|ar|es?){it}",
];

/// Unless one of these stands between the two: "send her the bill of 20 euros".
pub(crate) const NOT_MONEY: &str = "that|saying|about|que|diciendo|sobre|clic|click|e-?mail|mail|text|message|link|file|invoice|bill|\
     receipt|quote|offer|report|price|photo|correo|mensaje|texto|enlace|archivo|factura|recibo|ticket|presupuesto|\
     oferta|informe|precio|captura|foto";

/// They want the Return key, or what is written in a terminal to run.
pub(crate) const RETURN: &[&str] = &[
    "(?:press|hit|push|tap|click|pulsa|pulsar|presiona|presionar|aprieta|toca|teclea|dale|darle|dar|haz clic)\
     (?: (?:a|al|en|on|the|el|la|to|tecla|boton|key|button))* (?:enter|return|intro)",
    "{first}(?:run|execute|launch|start|install|deploy|build|commit|push|pull)|{first}(?:enter|intro)$|e intro$",
    "ejecut(?:a|ar|es?){it}|corr(?:e|er){it}|lanz(?:a|ar){it}|arranc(?:a|ar){it}|instal(?:a|ar){it}",
    r"haz (?:\w+ )?(?:commit|push|pull|deploy|build|merge|tests?)|git|npm|pnpm|npx|yarn|cargo|brew|docker",
];

/// Before one of the words above: the user does not want that, or not yet.
pub(crate) const NOT_THAT: &[&str] = &[
    "no|not|never|don't|dont|shouldn't|without|before|ready to|instead of|rather than",
    "nunca|jamas|sin|ni|tampoco|antes de|list[oa]s? para|en vez de|en lugar de|evita(?:r)?",
];

/// Nothing goes out, in words that no request has: "no le respondas". `{now}`:
/// "no le digas que llego tarde" only changes the message.
pub(crate) const NOTHING_SENT: &[&str] = &[
    "(?:don't|dont|do not|never) (?:text|message|e-?mail|mail|write|write to|tell|answer) {someone}{now}",
    r"(?:don't|dont|do not|never) (?:(?:post|tweet|share|comment)\b|answer$|(?:press|hit|click|push) the button)",
    r"no (?:les?|se l[aoe]s?) {digas}(?: al? \w+)?{now}|no (?:digas|respondas|contestes|comentes) nada\b|no respondas{now}",
    "no (?:lo subas|le des al? |(?:presiones|aprietes) (?:el |la )?(?:enter|intro|boton|tecla))",
];
/// They do it themselves. In "tell Ana I'll send it" that is what she hears.
pub(crate) const THEMSELVES: &[&str] = &[
    r"(?:i'll|i will|let me) (?:\w+ )?(?:send|press|hit|click|submit|post|publish|reply|answer|do (?:it|that))\b",
    r"yo (?:ya )?(?:se )?l[aoe]s? {envio}\b|(?:se )?l[aoe]s? {envio} yo\b|dejame (?:enviar|mandar|publicar)",
];
/// Nothing at all is done. "Don't change anything" is about the text.
pub(crate) const NOTHING_DONE: &[&str] = &[
    "(?:don't|dont|do not) (?:do|touch|press|click|run) anything{now}|do nothing{now}",
    "no (?:hagas|toques|pulses|ejecutes) nada{now}|no sigas{now}",
];
/// What may stand before one of the three above.
pub(crate) const BEFORE_A_NO: &str = "and|so|then|please|no|ok|okay|well|just|actually|freefall|\
     y|ya|que|oye|vale|bueno|por favor|luego|despues|manana|mas tarde";

/// These look like a refusal, or like something for somebody else, and are
/// neither.
pub(crate) const NOTHING_OF_IT: &[&str] = &[
    "(?:don't|dont|do not|never|stop) ask(?:ing)?(?: (?:again|anymore|anything|questions|for))?",
    "don't forget|why not|why don't you|no (?:te |se te )?olvid(?:es|e|ar)|por que no",
    "(?:tell|ask|answer|write back|write to|let|remind) (?:to )?(?:me|us|you)",
    // They do that themselves, or wonder whether to. With what to say it is for
    // whoever hears it: "I have to tell Ana that I'm late".
    "(?:(?:i|we) (?:have to|need to|must|should|want to|will)|should (?:i|we)|i'll|i'm (?:going to|gonna)|let me) \
     (?:\\w+ )?(?:ask|tell|answer) {someone}(?: first| about (?:it|this|that))?{now}",
    "(?:(?:tengo|tenemos|tendria|habria|hay) que|debo|debemos|deberia|necesito|quiero|voy a) \
     (?:\\w+ )?(?:preguntar|avisar|decir|pedir|consultar|comentar|contar|escribir|responder|contestar)\
     (?:les?|sel[oa]s?)?(?: (?:antes|primero))?(?: al? {someone})?(?: (?:antes|primero))?{now}",
    // "a reply", "his last post", "la compra"
    "(?:a|an|the|my|his|her|their|your|our|this|that|last|latest|first|next|new|every|each|any|no) \
     (?:reply|forward|text|message|e-?mail|mail|post|tweet|share|comment)",
    "(?:la|una|mi|tu|su|esta|esa|ultima) compra",
];

/// All of a clause: what was said before it does not count any more.
pub(crate) const TAKES_BACK: &str =
    "no+|espera(?:te)?|para|quieto|dejalo|olvidalo|cancela|wait|stop|hold on|cancel|never ?mind|leave it";

/// A text that is only written, for now.
pub(crate) const ONLY_WRITTEN: &str = "borrador|draft";
/// Unless that is what goes out: "send the draft".
pub(crate) const WRITTEN_GOES_OUT: &str =
    "(?:send|submit|publish|envia|manda|publica) (?:the|this|that|my|el|este|ese|mi) (?:borrador|draft)";

/// What comes after one of these is to be written: in Spanish, and in English.
pub(crate) const WRITES: [&str; 2] = [
    "escrib(?:e|es|ir|as|an)(?:me|te|nos)?(?:l[oa]s?)?|tecle(?:a|as|ar|es)(?:me)?(?:l[oa])?|\
     dict(?:a|as|ar|es)(?:me)?|pon que",
    "type|typing|write|writing",
];
/// At once behind that comes who gets it: "escribe a Ana", but "write a line".
pub(crate) const TO: [&str; 2] = ["al?", "to"];
/// Who gets a letter comes anywhere behind it.
pub(crate) const TO_OR_FOR: [&str; 2] = ["al?|para", "to|for|asking|telling"];
/// What may stand before one.
pub(crate) const BEFORE_A_TEXT: &str = "please|ok|okay|well|so|just|now|also|only|hey|freefall|let's|\
     (?:can|could|would|will) you|(?:i want|i need|i'd like) you to|por favor|porfa|vale|bueno|pues|venga|oye|mira|\
     ahora|entonces|tambien|solo|ya|aqui|ahi|no|que|me|puedes?|podrias?|si puedes|vamos a|\
     (?:quiero|queria|necesito|me gustaria|hay|tienes)(?: que)?";
/// Typed, it sends: "teclea intro", "type hello enter".
pub(crate) const KEYS_THAT_SEND: &str = "(?:.* )?(?:enter|intro)|return";
/// Who gets one of these is named behind it: "un correo corto para mi jefe".
pub(crate) const LETTERS: [&str; 2] = [
    "(?:(?:un|una|el|la|este|esta|otro|otra|a|an|the|this|another)(?: \\w+){0,2} )?\
     (?:correo|e-?mail|mail|mensaje|mensajito|nota|carta|whatsapp|sms|respuesta|texto|parrafo|felicitacion|invitacion|\
     disculpa|recordatorio|comentario|post|tuit|tweet|message|note|letter|text|reply|answer|response|reminder|card|\
     comment)",
    // "Thank you for your order" is the text itself.
    "(?:a|the|another)(?: \\w+){0,2} thank you",
];
/// So is who is greeted, and no more: "hola a Ana".
pub(crate) const GREETS: [&str; 2] = [
    r"(?:hola|felicidades|enhorabuena|gracias|(?:buen[oa]s|feliz) \w+) al?",
    r"(?:hi|hello|thanks|thank you|congratulations|(?:good|happy) \w+) to",
];
/// Nobody gets "hola a todos" by that.
pub(crate) const EVERYBODY: &str = "ti|vosotr[oa]s|tod[oa]s|ustedes|you|all|every(?:one|body)";
/// What a letter says begins with one of these.
pub(crate) const SAYING: &str = "que|si|that|saying|if|whether|(?:asking|telling) (?:for|if|whether|about|that)";
/// Nobody is named by "a las ocho", "a ver" or "to move the meeting".
pub(crate) const NOBODY: &[&str] = &[
    r"las? (?:\d+|una|dos|tres|cuatro|cinco|seis|siete|ocho|nueve|diez|once|doce)|\w+[aei]r(?:me|te|se|nos|l[oae]s?)?",
    "ver|partir|veces|lo|mi (?:me|no|si|tambien)|ti (?:te|no|si)|nosotr[oa]s|el le|ella le|todos nos|pesar|punto|\
     cambio|tiempo|diario|mano|continuacion|que|cuanto|donde|quien|por|fin|primera|ultima|mediodia|medianoche|casa|\
     final|menos|principio|parecer|dia|hoy|manana|(?:el )?(?:lunes|martes|miercoles|jueves|viernes|sabado|domingo)",
    "be|do|have|see|get|move|say|ask|thank|me|us|today|tomorrow|now|(?:mon|tues|wednes|thurs|fri|satur|sun)day",
];
/// Whoever reads it is there, or is no more than "him": "escribe en el grupo que…", "write him that…".
pub(crate) const READERS: &[&str] = &[
    "^(?:back|him|her|them|us)",
    "(?:en|in|on) (?:(?:el|nuestro|mi|the|our) )?(?:grupo|canal|group|channel)",
    "(?:en|in|on) (?:(?:el|the) )?(?:chat|conversacion|hilo|conversation|thread) (?:del?|con|with|of)",
    r"in \w+'s (?:chat|group|channel|conversation|thread)",
];
/// So is who gets a letter: "un mensaje pidiéndole que venga".
pub(crate) const TELLING_THEM: &str = r"\w+ndo(?:les?|sel[oa]s?)";
/// Behind the text, or alone: something is pressed that may send it. What else sends is in [`REQUESTS`].
pub(crate) const PRESSES: &[&str] = &[
    "pulsa|pulsar|presiona|presionar|aprieta|apretar|toca|haz cli[ck]k?|clic|click|press|hit|tap|push",
    "(?:dale|darle|dar) (?:a|al|a la) (?:enviar|envio|mandar|enter|intro|return|boton|tecla|publicar|buscar|aceptar|\
     siguiente)",
    // And no more: "y busca", "and go".
    "(?:enter|intro|return|dale|go|submit|busca(?:l[oa]s?)?|buscar(?:l[oa]s?)?|search(?: for it| it)?|\
     ejecuta(?:l[oa]s?)?|(?:run|execute) it|continua|continue|sigue|siguiente|next|entra|inicia sesion|\
     (?:log|sign) (?:in|up)|acepta|accept|confirma|confirm|guarda(?:l[oa]s?)?|save(?: it)?)\
     (?: (?:ya|por favor|porfa|please|now|ahora|then))*$",
    r"(?:busca|search|look (?:up|for)|google|find) \w+",
];
/// What may stand before a request that sends.
pub(crate) const BEFORE_A_REQUEST: &str = "please|ok|okay|yes|just|now|also|finally|(?:can|could|would|will) you|\
     (?:i want|i need|i'd like) (?:you )?to|help me|por favor|porfa|vale|si|venga|ahora|entonces|tambien|ya|finalmente|\
     por ultimo|al final|directamente|que|me|te|se|les?|l[oa]s?|se l[oa]s?|le das al?|puedes|podrias|ayudame a|\
     (?:quiero|queria|necesito|me gustaria|hay|tienes|vamos)(?: que| a)?";
/// Whoever talks wants it: "mándame la ubicación", "¿me respondes hoy?". Not so "mándamelo".
pub(crate) const FOR_ME: &[&str] = &[
    r"me (?:[^l]|l[^oa])\w*|(?:(?:re)?envi|mand)\w*me",
    "(?:send|text|e-?mail|message|forward|tell|ask|answer|let|remind|write back) (?:me|us)",
];

/// It goes on with the request before.
pub(crate) const REFERS_BACK: &str =
    "tambien|tampoco|lo mismo|otra vez|de nuevo|too|also|as well|the same|again|one more|uno mas|una mas";

/// Words of a yes.
pub(crate) const YES: &[&str] = &[
    "yes|yeah|yep|yup|sure|ok|okay|go ahead|go for it|do it|please do|right|correct|absolutely|of course|sounds good",
    "all right|alright|confirm(?:ed)?|accept",
    "si|sip|vale|venga|dale|adelante|hazlo|claro|por supuesto|perfecto|correcto|exacto|eso es|de acuerdo|esta bien",
    "me parece bien|confirm(?:o|a|ado|alo)|acept(?:o|a|alo)|pulsalo|dale a enviar",
];

/// Said to something that waits for them these are a yes, too.
pub(crate) const GOES_ON: &str = "go on|continue|keep going|carry on|proceed|sigue|siga|continua|procede|tira";

/// Thanks and praise. Somebody else in the room can be meant, and for money that
/// is no yes.
pub(crate) const THANKS: &str = "(?:many )?thanks|thank you(?: (?:so|very) much)?|let's go|great|perfect|(?:very )?good|fine|nice|cool|\
     no problem|(?:muchas |mil )?gracias|vamos|genial|(?:muy )?bien|estupendo|fenomenal|guay|sin problemas?|ningun problema";

/// Words of a no, beside the ones that take a request back.
pub(crate) const NO: &str = "nope|nah|not|never|don't|dont|hang on|forget it|(?:one|a|just a) (?:moment|second|minute)|\
     nunca|jamas|cancelalo|anulalo|ni hablar|para nada|un (?:momento|segundo)";

/// Words that change nothing of a no.
pub(crate) const WITH_A_NO: &str = "yet|better|thanks|thank you|for now|way|i|do|want|to|press|hit|click|\
     todavia|aun|mejor|gracias|de momento|por ahora|quiero|hace falta|me|te|se l[oa]s?|les?|los|las|hagas|clic|pulses|\
     des|al?|enter|intro";

/// Words that change nothing of an answer.
pub(crate) const FILLERS: &str = "please|por favor|now|right now|ya|ahora|ahora mismo|que|pues|and|y|it|them|that|this|lo|eso|just|then|entonces|\
     freefall|the|el|la|mensaje|correo|respuesta|message|e-?mail|mail|reply";

/// They want to be asked, told or shown it before it is done.
pub(crate) const ASKS_FIRST: &[&str] = &[
    // These need no "first".
    r"(?:ask|asking|get|wait for|need) (?:me )?(?:for )?my {leave}\b",
    r"ask(?:ing)? me (?:for )?(?:permission|approval|confirmation)\b",
    r"ask(?:ing)? (?:for )?(?:permission|approval|confirmation)(?:$|,| {before})",
    r"(?:check|checking|check in|confirm|confirming|clear (?:it|that|this)) with me\b",
    r"run (?:it|that|this|them|everything) (?:by|past) me\b",
    "always ask(?: me)?(?:$|,)|ask me if you (?:can|may|should)",
    "(?:want|like|prefer) (?:you to ask me|to be asked)(?:$|,| {before})|ask me(?:$|,)",
    "wait (?:until|till|for) (?:i|me) (?:to )?(?:say|tell|confirm|approve|check|see|read|review|ok)",
    "only (?:when|if|after) i (?:say|tell|confirm|approve|ok)",
    r"ask(?:ing)? (?:me )?(?:first\b|{before}|before (?:any|each|every)\b)|confirm {before}",
    "(?:tell|show|warn|notify) me {before}|let me know {before}|heads?.up {before}",
    r"(?:show|read) (?:it|that|this|them|the \w+|me \w+ \w+) (?:back )?(?:to me )?{before}|send (?:it|them) to me {before}",
    r"(?:show|read) me(?: [^\s,]+){1,5} before {it_goes}\b",
    r"(?:let me|i want to|i'd (?:like to|rather)|i need to|i have to) {check}(?: [^\s,]+){0,5} {before}",
    r"before (?:you|\w+ing)\b[^,]*,? (?:(?:ask|tell|show|let) me|(?:check|confirm) with me)\b",
    // "el permiso" is what somebody else gives.
    r"(?:me pid[ea]s|pid[ea]me|pedirme|pedidme|me (?:\w+ ){1,3}pedir)(?: \w+){0,2} {permiso}\b",
    // Not "the page me pide permiso".
    r"(?:(?:^|, |(?:y|que|siempre|antes|primero|mejor) )pid[ea]s?|pedir) (?:siempre |antes |primero )*{permiso}{del_todo}",
    r"(?:espera\w*|solo con|necesitas|pid[ea]s?|pedir|hasta tener)(?: a| tener| por)* mi {leave}\b",
    r"confirm\w* (?:conmigo\b|antes de {hacer})|{quiero} dar(?:te)? (?:mi )?{leave}\b",
    r"espera\w*(?: hasta| a)? que (?:yo )?(?:te )?(?:l[oa]s? )?{yo}\b",
    r"(?:solo|unicamente) (?:si|cuando) (?:yo )?te (?:l[oa]s? )?(?:di[gj]|confirm|avis)",
    r"(?:pregunt|consult)\w*me(?:l[oa]s?)?(?: a mi)?(?:$|,| (?:siempre )?(?:primero|antes)(?:$|,| [^d\s]| d[^e]| de (?:cada|nada)\b))",
    r"pregunta(?:r|s)? (?:siempre )?{antes}|antes de {hacer}[^,]*,? pregunta(?:$|,)",
    r"pregunt\w*me si (?:quiero|puedes|debes|(?:se )?l[oa]s? \w+s\b)",
    r"{dime}(?:l[oa]s?)?(?: \w+){0,5} antes de {hacer}|{dime}(?:l[oa]s?)?(?: (?:el|la|los|las) \w{3,})? {antes}",
    r"me (?:l[oa]s? )?(?:(?:puedes|podrias|debes|tienes que) )?{dices}\b(?: \w+){0,5} {antes}",
    r"(?:antes|primero),? (?:me (?:l[oa]s? )?{dices}|(?:pregunt|consult|avis)\w*me|{dime}l[oa]s?)\b",
    r"antes de {hacer}[^,]*,? (?:me (?:l[oa]s? )?{dices}|{dime}(?:l[oa]s?)?|{quiero} (?:{mirar}|que l[oa]s? {yo}))\b",
    r"{quiero} {mirar}(?:l[oa]s?(?: yo)?| (?:el|la|los|las) \w{3,}(?: \w+){0,3})? {antes}",
    r"que (?:yo )?l[oa]s? {yo}(?: yo)? {antes}",
];

/// Only with a no they want to be asked: "don't send it without asking me".
pub(crate) const WITHOUT_ASKING: &[&str] = &[
    r"without (?:first )?(?:asking|checking|confirming)(?:$|,| (?:me|first|for|with me)\b)",
    r"without (?:telling|showing|warning|letting) me\b|without me \w+ing",
    r"without (?:my|permission|approval|confirmation)\b",
    "(?:until|till|unless|before) (?:i|i've|i have|i had) (?:say|said|tell|told|give|gave|given|ok|confirm|approve)",
    "(?:until|till|unless|before) (?:i|i've|i have|i had) (?:see|seen|read|check|review)",
    r"sin (?:antes )?(?:preguntar|consultar|avisar|pedir permiso)(?:$|,| (?:antes|primero|nada)\b)",
    r"sin (?:antes )?(?:pedirme|{dime}(?:l[oa]s?)?)(?: nada)?\b|sin (?:tener )?(?:mi )?{leave}\b",
    r"(?:sin|hasta) que (?:yo )?(?:no )?(?:te )?(?:l[oa]s? )?{yo}\b",
];

/// What the names in braces of these two stand for.
pub(crate) const ASKING: &[(&str, &str)] = &[
    (
        "{before}",
        r"(?:(?:first|beforehand)(?:$|,| (?:and|then|before|if)\b)|before(?:$|,| {it_goes}\b))",
    ),
    (
        "{it_goes}",
        r"(?:you|anything|everything|\w+ing|(?:it|that|this|they)(?: goes| go| gets| leaves|{is_sent}))",
    ),
    ("{is_sent}", "(?:'s| is| are) (?:sent|posted|published|deleted|gone)"),
    (
        "{check}",
        "(?:see|read|check|review|approve|confirm|sign off|look (?:at|over|(?:it|them) over)|(?:have|take) a look)",
    ),
    ("{del_todo}", r"(?:$|,| (?:siempre|para todo)\b| {antes})"),
    (
        "{antes}",
        r"(?:(?:antes|primero)(?:$|,| (?:y|que nada|a mi)\b)|antes de {hacer})",
    ),
    (
        "{hacer}",
        r"(?:que (?:(?:\w+ ){0,3}\w+[ae]s\b|salga|se (?:{envia}))|dar|(?:{envia}|{cambia}|{sigue})\w*r)",
    ),
    (
        "{envia}",
        "envi|reenvi|mand|contest|respond|escrib|public|sub|compart|llam|invit|entreg|firm|transfer|pag|compr",
    ),
    (
        "{cambia}",
        "borr|elimin|quit|vaci|archiv|cerr|cancel|cambi|mov|toc|guard|pon|us|abr|descarg|instal|reserv|gast",
    ),
    ("{sigue}", "hac|segu|continu|actu|ejecut|lanz|puls|acept|rechaz|confirm"),
    (
        "{yo}",
        "(?:diga|confirme|avise|vea|lea|revise|repase|mire|compruebe|apruebe|de (?:el |mi )?{leave})",
    ),
    (
        "{leave}",
        "(?:permission|ok|okay|approval|confirmation|consent|go-ahead|visto bueno|si|{permiso})",
    ),
    (
        "{permiso}",
        "(?:permiso|confirmacion|aprobacion|autorizacion|(?:el|un) (?:ok|okay|visto bueno|si))",
    ),
    (
        "{dime}",
        r"(?:pregunt|consult|avis|inform|ensen|muestr|mostr|lee|confirm|di|decir)\w*me",
    ),
    (
        "{dices}",
        r"(?:pregunt|consult|avis|ensen|muestr|mostr|confirm|dic|dig|dec|lee|lea)\w*[rs]",
    ),
    (
        "{quiero}",
        "(?:dejame|deja|quiero|quisiera|me gustaria|prefiero|necesito|tengo que)",
    ),
    (
        "{mirar}",
        "(?:ver|leer|revisar|repasar|mirar|comprobar|aprobar|confirmar|echar(?:l[ea]s?)? un (?:vistazo|ojo))",
    ),
];

/// They do not want to be asked any more.
pub(crate) const ASKS_NO_MORE: &str =
    "no (?:me )?(?:preguntes|consultes|avises|pidas permiso)|(?:don't|dont|do not|never|stop|need to) ask(?:ing)?";

/// Before what somebody else is told.
pub(crate) const SAYS: &str = "tell|text|remind|message|email|write|reply|answer|ask|warn|dile|diles|escribe|escribele|escribir|\
     responde|respondele|contesta|contestale|mandale|recuerdale|pidele|avisa";

/// Before being asked: they do not want it.
pub(crate) const NO_NEED: &str = "no|not|never|don't|dont|needn't|stop|quit|without|instead of|nunca|jamas|nada|ni|tampoco|sin|deja de|dejes de|\
     para de|en vez de|en lugar de";
/// But here they do.
pub(crate) const NO_REFUSAL: &str =
    "don't forget|why not|why don't you|why didn't you|can't you|no (?:te |se te )?olvid(?:es|e|ar)|por que no";

/// With one of these nothing is done unasked.
pub(crate) const NOT_OR_WAIT: &str =
    "no|not|never|nothing|don't|dont|can't|wait|hold|nunca|jamas|nada|ni|tampoco|espera|esperate|esperar";
