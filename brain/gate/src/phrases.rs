//! What the user is told about a line, in English and in Spanish: one plain
//! sentence, as somebody says it who is about to do it. Never a key and never
//! a place on the screen.

use crate::effect::Effect;

/// `{}` is for a name in its quotes, for an amount or for an app.
pub(crate) type Phrase = [&'static str; 2];

pub(crate) const CLOSE_TAB: Phrase = ["Close this tab", "Cierro esta pestaña"];
pub(crate) const CLOSE_WINDOW: Phrase = ["Close the window", "Cierro la ventana"];
pub(crate) const CLOSE_WINDOWS: Phrase = ["Close all windows", "Cierro todas las ventanas"];
pub(crate) const QUIT: Phrase = ["Quit {}", "Cierro {}"];
pub(crate) const QUIT_THIS: Phrase = ["Quit this app", "Cierro esta app"];
pub(crate) const LOG_OUT: Phrase = ["Log you out", "Cierro tu sesión"];
pub(crate) const LOCK: Phrase = ["Lock the screen", "Bloqueo la pantalla"];

pub(crate) const DELETE: Phrase = ["Delete {}", "Borro {}"];
pub(crate) const DELETE_IT: Phrase = ["Delete it", "Lo borro"];
pub(crate) const DELETE_SELECTED: Phrase = ["Delete what is selected", "Borro lo seleccionado"];
pub(crate) const DELETE_TEXT: Phrase = ["Delete the text", "Borro el texto"];
pub(crate) const REMOVE: Phrase = ["Remove {}", "Quito {}"];
pub(crate) const REMOVE_IT: Phrase = ["Remove it", "Lo quito"];
pub(crate) const EMPTY_TRASH: Phrase = ["Empty the trash", "Vacío la papelera"];

pub(crate) const PAY: Phrase = ["Pay {}", "Pago {}"];
pub(crate) const PAY_IT: Phrase = ["Make the payment", "Hago el pago"];
pub(crate) const BUY_IT: Phrase = ["Buy it", "Lo compro"];
pub(crate) const ORDER_IT: Phrase = ["Place the order", "Hago el pedido"];

pub(crate) const SEND: Phrase = ["Send {}", "Envío {}"];
pub(crate) const SEND_IT: Phrase = ["Send it", "Lo envío"];
pub(crate) const SEND_MAIL: Phrase = ["Send the mail", "Envío el correo"];
pub(crate) const SEND_MESSAGE: Phrase = ["Send the message", "Envío el mensaje"];
pub(crate) const SEND_MESSAGE_TO: Phrase = ["Send the message to {}", "Envío el mensaje a {}"];
pub(crate) const SEND_MONEY: Phrase = ["Send the money", "Envío el dinero"];
pub(crate) const SEND_WRITTEN: Phrase = ["Send what is in {}", "Envío lo escrito en {}"];
pub(crate) const PUBLISH: Phrase = ["Publish it", "Lo publico"];

pub(crate) const RUN: Phrase = ["Run {}", "Ejecuto {}"];
pub(crate) const RUN_WRITTEN: Phrase = ["Run the command", "Ejecuto el comando"];

pub(crate) const SIGN_IN: Phrase = ["Sign in", "Inicio sesión"];
pub(crate) const TYPE_PASSWORD: Phrase = ["Type your password", "Escribo tu contraseña"];
pub(crate) const LEAVE: Phrase = ["Cancel the subscription", "Te doy de baja"];

pub(crate) const PRESS: Phrase = ["Press {}", "Pulso {}"];
pub(crate) const PRESS_NEAR: Phrase = ["Press something in {}", "Pulso algo de {}"];
pub(crate) const CONFIRM: Phrase = ["Confirm what is on the screen", "Confirmo lo que hay en pantalla"];
pub(crate) const PRESS_UNNAMED: Phrase = ["Press something without a name", "Pulso algo que no tiene nombre"];
/// Nobody knows what is there, only what they asked for.
pub(crate) const MAY_DELETE: Phrase = ["Press something that may delete", "Pulso algo que quizá borre"];
pub(crate) const MAY_PAY: Phrase = ["Press something that may pay", "Pulso algo que quizá pague"];
pub(crate) const MAY_SEND: Phrase = ["Press something that may send", "Pulso algo que quizá envíe"];

pub(crate) const OPEN: Phrase = ["Open {}", "Abro {}"];
pub(crate) const OPEN_MENU: Phrase = ["Open the menu of {}", "Abro el menú de {}"];
pub(crate) const OPEN_RUN: Phrase = ["Open the Run box", "Abro la ventana Ejecutar"];
pub(crate) const DROP: Phrase = ["Drop it on {}", "Lo suelto en {}"];
pub(crate) const TYPE: Phrase = ["Type {}", "Escribo {}"];
pub(crate) const SHORTCUT: Phrase = ["Use a keyboard shortcut", "Uso un atajo de teclado"];
pub(crate) const GO_ON: Phrase = ["Go on", "Sigo adelante"];

/// After another one.
pub(crate) const IN: Phrase = [" in {}", " en {}"];
pub(crate) const AND_SEND: Phrase = [" and send it", " y lo envío"];

/// A button whose name says what it does and nothing more.
pub(crate) struct Named {
    pub does: Effect,
    /// The whole name, in small letters without accents, signs and amounts.
    pub names: &'static str,
    pub says: Phrase,
    /// With the amount, or with what a dialog asks to delete.
    pub about: Phrase,
}

/// Of each effect the first also says what an "OK" in a dialog does.
pub(crate) const BUTTONS: &[Named] = &[
    Named {
        does: Effect::Sends,
        names: "send|submit|enviar|mandar",
        says: SEND_IT,
        about: SEND,
    },
    Named {
        does: Effect::Sends,
        names: "send (?:a |the )?message|enviar (?:el |un )?mensaje",
        says: SEND_MESSAGE,
        about: SEND,
    },
    Named {
        does: Effect::Sends,
        names: "send (?:an? |the )?(?:e ?)?mail|enviar (?:el |un )?(?:correo|e ?mail)",
        says: SEND_MAIL,
        about: SEND,
    },
    Named {
        does: Effect::Sends,
        names: "publish|post|tweet|publicar",
        says: PUBLISH,
        about: PUBLISH,
    },
    Named {
        does: Effect::Pays,
        names: "pay|make (?:the |a )?payment|pagar|(?:hacer|realizar) (?:el |un )?pago|(?:confirm|confirmar) (?:the |el )?(?:payment|pago)",
        says: PAY_IT,
        about: PAY,
    },
    Named {
        does: Effect::Pays,
        names: "buy|purchase|comprar",
        says: BUY_IT,
        about: PAY,
    },
    Named {
        does: Effect::Pays,
        names: "(?:place|submit|confirm) (?:an |the |my |your )?order|order now|(?:hacer|realizar|tramitar|confirmar) (?:el |un |mi |tu )?pedido",
        says: ORDER_IT,
        about: PAY,
    },
    Named {
        does: Effect::Pays,
        names: "send (?:the )?money|transfer(?: (?:the )?(?:money|funds))?|enviar (?:el )?dinero|transferir(?: (?:el )?dinero)?",
        says: SEND_MONEY,
        about: SEND,
    },
    Named {
        does: Effect::Deletes,
        names: "delete|erase|move to (?:the )?(?:trash|bin)|borrar|eliminar|suprimir|(?:enviar|mover|trasladar) a la papelera",
        says: DELETE_IT,
        about: DELETE,
    },
    Named {
        does: Effect::Deletes,
        names: "remove",
        says: REMOVE_IT,
        about: REMOVE,
    },
    Named {
        does: Effect::Deletes,
        names: "empty (?:the )?(?:trash|bin)|vaciar (?:la )?papelera",
        says: EMPTY_TRASH,
        about: EMPTY_TRASH,
    },
    Named {
        does: Effect::Leaves,
        names: "unsubscribe|cancel (?:my |the |your )?subscription|dar(?:me|se) de baja|cancelar (?:la |mi |tu )?suscripcion",
        says: LEAVE,
        about: LEAVE,
    },
    Named {
        does: Effect::SignsIn,
        names: "sign in|log ?in|iniciar sesion",
        says: SIGN_IN,
        about: SIGN_IN,
    },
];

/// They agree to what stands beside them. The whole name.
pub(crate) const AGREES: &str = "ok|okay|yes|confirm|continue|accept|agree|done|si|confirmar|continuar|aceptar|hecho";
/// "Yes, delete" and "Delete now" say no more than "Delete".
pub(crate) const BEFORE_IT: &str = "(?:yes|ok|confirm|si|confirmar|aceptar)(?: (?:and|y))?";
pub(crate) const AFTER_IT: &str =
    "it|now|anyway|forever|permanently|ahora|ya|de todos modos|definitivamente|para siempre";
