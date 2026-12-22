//! The words that tell a text from what to write about, where and for whom, of
//! both languages: people mix them. A row that is a list of ways is for
//! [`fits`](crate::pattern::fits), and one word long where it says nothing.

/// People begin a message with one.
pub const GREETS: &str = "hola|holi|buenas|buenos|buen|hey|ey|hello|hi|dear|querido|querida|estimado|estimada|\
                          estimados|gracias|muchas|muchisimas|mil|vale|ok|okay|okey|sí|yes|yeah|yep|nope|sure|\
                          perfecto|perfecta|genial|estupendo|guay|great|perfect|nice|cool|awesome|perdona|perdon|\
                          disculpa|enhorabuena|felicidades|feliz|felices|congrats|congratulations|happy|welcome|\
                          bienvenido|bienvenida|good|bye|adios|venga|bueno|tranquilo|tranquila|encantado|encantada|\
                          recibido|entendido|anotado|copiado|received|fine|cheers|wow|jaja|jajaja|haha";
/// After only one of these, thanks are for the agent.
pub const HELLO: &str = "hola|holi|buenas|hey|ey|hello|hi";
/// A sentence goes on after one: about oneself, to another, about how
/// something is or what became of it.
pub const TELLS: [&str; 5] = [
    "yo|me|te|nos|os|le|les|se|no|es|está|hay|era|son|fue|estan",
    "sé|llego|llegamos|voy|vamos|vas|vengo|venimos|vienes|estoy|estamos|estas|estaba|estare|estaremos|soy|somos|eres|\
     tengo|tenemos|tienes|tenia|quiero|queremos|quieres|queria|necesito|necesitamos|necesitas|creo|creemos|crees|\
     pienso|espero|esperamos|puedo|podemos|puedes|podrias|podriamos|podria|acabo|acabamos|he|hemos|has|salgo|salimos|\
     llevo|llevamos|veo|vemos|mando|envio|paso|quedo|quedamos|confirmo|confirmamos|acepto|prefiero|propongo|adjunto|\
     escribo|llamo|hago|hacemos|haces|hare|haremos|ire|iremos|llegare|llegaremos|hablamos|seguimos|sigo|sabes|sabemos|\
     entiendo|siento|lamento|recuerdo|deberiamos|deberias|deberia|gustaria|preferiria|querria|busco|trabajo|\
     teletrabajo|pregunto|digo|subo|bajo|abrimos|decimos|subimos|pedimos|vivimos|vuelvo|entro|cierro|reviso|apunto|\
     miro|cojo|recojo|pido|pongo|dejo|saco|traigo|compro|pruebo|termino|empiezo|contesto|respondo|supongo|imagino|\
     prometo|agradezco",
    "hecho|listo|lista|confirmado|enviado|aprobado|solucionado|arreglado|resuelto|terminado|pagado|reservado|\
     cancelado|aceptado|apuntado|actualizado|publicado|subido|done|fixed|sent|approved|confirmed|agreed|noted|merged|\
     deployed",
    "i|i'm|i'll|i've|i'd|we|we're|we'll|we've|you|you're|you'll|he's|she|she's|they|they're|it's|it'll|that's|there's|\
     here's|what's|let's|don't|can't|won't|didn't|doesn't|isn't|thanks|thank|sorry|see|have|take|let|please|got|\
     looking|coming|going|running|almost|just|maybe|not|hope|wish|sounds|looks|works|lgtm|btw|fyi",
    ASKS_OTHERS,
];
/// What people ask of each other, and of another agent. With an ending such
/// as "y envíalo" it is one more thing to do.
pub const ASKS_OTHERS: &str = "mira|revisa|arregla|anade|haz|quita|cambia|corre|ejecuta|prueba|borra|crea|abre|cierra|\
                               busca|explica|resume|traduce|comprueba|actualiza|implementa|despliega|instala|sube|\
                               baja|usa|sigue|continua|espera|recuerda|deja|prepara|dime|dame|mandame|enviame|pasame|\
                               llamame|avisame|cuentame|explicame|confirmame|hazme|dejame|hazlo|ven|genera|mejora|\
                               optimiza|refactoriza|renombra|mueve|ajusta|configura|corrige|traduce|valida|reescribe|\
                               simplifica|investiga|analiza|compra|trae|reserva|pide|coge";
/// Only with the thing: "type check" is a noun, and "type check the logs" is
/// not.
pub const ASKS_OTHERS_IN_ENGLISH: &str = "fix|check|run|update|explain|show|create|remove|make|call|tell|send|give|be|\
                                          refactor|implement|review|find|look|debug|rename|move|use|install|deploy|\
                                          build|test|replace|translate|rewrite|summarize|summarise|clean|improve|\
                                          investigate|add|change|set|put|log|handle|ensure|convert|extract|generate|\
                                          split|merge|delete|keep|start|stop|sort|filter|wrap|document|simplify|\
                                          upgrade|migrate|revert|commit|push|verify|compare|read|parse|validate";
pub const THE_THING: &str = "the|this|that|these|those|all|a|an|my|your|our|every|each|it|me|us|them|if|why|how|what";
/// "Can you…", "is it…".
pub const ASKING: &str = "can|could|would|will|do|did|does|are|is|was|have|has|should|shall|can't|isn't|aren't|won't|\
                          doesn't|didn't";
pub const ASKED: &str = "you|we|i|it|he|she|they|the|this|that|there|your|my|anyone|somebody";
/// What takes more than one word to tell.
pub const SAYS: [&str; 24] = [
    "de acuerdo|nada",
    "ni idea",
    "por supuesto",
    "en camino|ello",
    "sin problema|problemas",
    "hasta luego|manana|pronto|ahora",
    "lo siento|tengo|tenemos|miro|miramos|vemos|veo|hablamos|dejamos|hago|hacemos|mando|envio|reviso|confirmo|hare|sé",
    "qué tal|bien|guay|pena|va|bueno|fuerte|lastima|alegria|ganas",
    "claro que sí|no",
    "todo bien|listo|perfecto|correcto|claro",
    "un momento|segundo|minuto|abrazo|beso|placer|gusto",
    "que aproveche|descanses|descanseis|descanse",
    "buena|gran|good|great|nice idea|pregunta|question|point|trabajo|job|work|catch",
    "on my way",
    "on it",
    "of course",
    "all good|set|right",
    "it looks|works|is|was|seems|needs|does|doesn't|isn't|should|will|can|has",
    "thank you for your",
    "thanks for your",
    "happy|glad|excited to",
    "please find",
    "best|kind|warm regards|wishes",
    "have a great|good|nice|lovely",
];
/// The whole of an answer, often to another agent: "sí, hazlo".
pub const APPROVES: [&str; 2] = [
    "sí|si|vale|ok|okay|perfecto|venga|genial|yes|sure hazlo|dale|adelante|sigue|continua|procede",
    "sí|si|vale|ok|okay|yes|yeah|sure|perfect go|do|continue|proceed [ahead|on|it|that|this]",
];
/// "Lo miro", "la tengo".
pub const IT: &str = "lo|la|los|las";
/// After it these are verbs. Without it some of them are things: "un aviso".
pub const DONE_WITH_IT: &str = "compruebo|consulto|arreglo|pago|aviso|cuento|estudio|cobro|cambio|gestiono|preparo|\
                                soluciono|verifico|anoto|averiguo|valoro|comento|reenvio|adelanto|explico|facilito|\
                                facturo|reservo|cancelo|anulo|devuelvo|organizo|resuelvo|uso|cuelgo|encargo|imprimo|\
                                firmo|corrijo|mejoro";
/// What may follow "te", "lo", "nos" and "se": nobody says "te llego".
pub const I_DO_TO_YOU: &str = "dejo|espero|mando|envio|reenvio|paso|llamo|digo|confirmo|adjunto|escribo|veo|quiero|debo|\
                               aviso|cuento|explico|recuerdo|pongo|traigo|llevo|doy|pido|presto|regalo|invito|compro|\
                               busco|recojo|cojo|hago|contesto|respondo|agradezco|prometo|propongo|preparo|reservo|\
                               guardo|devuelvo|enseno|acompano|ayudo|sigo|echo|comento|resumo|copio|comparto|subo|\
                               bajo|saco|cambio|apunto|presento|felicito|entiendo|creo|oigo|escucho|leo|pago|\
                               transfiero|puedo|he|has|hemos|vas|queria|acuerdas|sabes|importaria|apetece";
pub const I_DO_IT: &str = "digo|doy|tengo|tenemos|dejo|dejamos|veo|vemos|subo|subimos|bajo|mando|mandamos|envio|enviamos|hago|\
                           hacemos|miro|miramos|reviso|revisamos|pongo|ponemos|saco|traigo|compro|pruebo|termino|he|\
                           hemos|ha|han|siento|sé|necesito|necesitamos|quiero|queremos|entiendo|espero|pido|busco|\
                           paso|llevo|recojo|cojo|apunto|cierro|confirmo|adjunto|llamo|hablamos|pensamos|sabemos";
/// What follows "lo tengo" when nothing else is meant: a time, a place, how.
pub const WITH_IT: [&str; 2] = [
    "yo|casi|todo|toda|todos|todas|muy|mucho|muchisimo|bien|mal|mejor|claro|listo|lista|en|con|para|por|desde|hasta|\
     sin|y|e|o|pero|cuando|si|aunque|porque|pronto|antes|aqui|ahi|enseguida|otra|no",
    "a las|la|primera|ultima|mediodia",
];
pub const HAVE: &str = "he|ha|hemos|han";
pub const DONE_TO_IT: &str = "hecho|dicho|visto|puesto|escrito|abierto|resuelto|devuelto|impreso";
/// "He quedado": there is nothing that they did it to.
pub const NOT_DONE_TO_IT: &str = "quedado|llegado|salido|ido|venido|estado|sido|tenido|podido|querido";
pub const WE_DO_TO_US: &str = "vemos|vamos|hablamos|llamamos|encontramos|quedamos|apuntamos|ponemos|hemos|conocemos|\
                               juntamos|reunimos|pasamos|volvemos|escribimos|acercamos|animamos";
pub const IT_DOES_TO_US: &str = "ha|han|va|van|viene|vienen|vendria|parece|parecen|gusta|gustan|gustaria|encanta|\
                                 encantan|encantaria|queda|quedan|falta|faltan|toca|conviene|interesa|hace|hacen|\
                                 llega|llegan|sirve|importa|cuesta|llama|llaman|avisa|avisan|espera|esperan|puede|\
                                 pueden|dice|dicen|da|dan|debe|deben|pide|piden";
/// "Las cinco": they end as "las cojo" does.
pub const NUMBERS_IN_O: &str = "cuatro|cinco|ocho|veinticuatro|veinticinco|veintiocho";
/// "A ti te toca" tells, and "a ti" says who gets it.
pub const TO_WHOM: &str = "mí|mi|ti|él|ella|nosotros|nosotras|vosotros|vosotras|ellos|ellas|usted|ustedes";
pub const WHOM: &str = "me|te|le|nos|os|les|se";
/// Before a sentence: "mañana no puedo", "pues no lo sé".
pub const WHEN: [&str; 4] = [
    "manana|hoy|ahora|luego|despues|ayer|anoche|ya|tambien|tampoco|aun|todavia|entonces|pues|pero|ademas|igual|quiza|\
     quizas|seguro|siempre|nunca|casi|tomorrow|today|now|later|yesterday|so|but",
    "ahora mismo",
    "esta tarde|noche|manana|semana",
    "el|este lunes|martes|miercoles|jueves|viernes|sabado|domingo|finde",
];
/// What names a thing begins with, and the verbs that say something of it:
/// "la reunión es a las diez".
pub const THINGS: [(&str, &str); 2] = [
    (
        "el|la|los|las|un|una|unos|unas|mi|mis|tu|tus|su|sus|nuestro|nuestra|nuestros|nuestras|este|esta|estos|estas|\
         ese|esa|esos|esas|aquel|aquella|esto|eso|aquello|algo|todo|toda|todos|todas|otro|otra|otros|otras|cada",
        "es|son|está|estan|fue|fueron|va|van|hay|tiene|tienen|sale|salen|llega|llegan|empieza|empiezan|termina|\
         funciona|funcionan|falta|faltan|queda|quedan|parece|viene|vienen|puede|pueden|debe|necesita|necesitan|quiere|\
         quieren|ha|han|sigue|siguen|acaba|acaban|caduca|caducan|cuesta|cuestan|cambia|pasa|pasan|incluye|da|dan|deja|\
         hace|hacen|lleva|llevan|tarda|tardan|dice|dicen|sirve|gusta|gustan|encanta|importa|falla|fallan|vuelve|\
         aparece|aparecen|aterriza|despega|sobra|sobran|cierra|cierran|abre|abren|responde|carga|pierde|muestra|\
         devuelve|entra|cabe|duele|pide|trae|cumple|arranca|compila|tengo|tenemos|puedo|podemos|quiero|voy|vamos|\
         estoy|estamos|llego|creo|necesito|no|se|me|te|nos|os|le|les",
    ),
    (
        "the|an|my|your|his|her|our|their|this|that|these|those|some|every|all|another|each|something|everything",
        "is|are|was|were|has|have|had|will|would|can|can't|could|won't|isn't|aren't|wasn't|doesn't|didn't|hasn't|\
         should|must|might|may|needs|works|looks|feels|seems|sounds|makes|takes|keeps|gets|goes|comes|says|starts|\
         ends|costs|passes|fails|runs|loads|shows|opens|closes|breaks|crashes|returns|helps|depends|expires|failed|\
         broke|crashed|arrived|worked|finished|passed|shipped|expired|started|ended|stopped|changed|happened|still|\
         just|never|also|applies|includes|covers|brings|leaves|offers|requires|remains|came|went",
    ),
];
/// "Enviado el presupuesto", "recibida la transferencia".
pub const THE_THING_DONE: &str = "el|la|los|las|mi|mis|tu|tus|su|sus|vuestro|vuestra|vuestros|vuestras|nuestro|nuestra";
/// It may follow "la" and "the" at once. Another verb there is a noun.
pub const IS: &str = "es|son|está|estan|is|are|was|were|has|have|will|can|can't|isn't|aren't|won't";
/// After these, any verb may: "todo va bien", "this looks great".
pub const ALONE: &str = "esto|eso|aquello|todo|this|that|these|those|everything";
/// Says which thing: "el precio que está arriba".
pub const WHICH: &str = "que|quien|donde|cuando|como|si|cuyo|cuya|that|which|who|where|when|how|what|if|whose";
/// With a question mark they begin a text, and else they say what to write.
pub const QUESTIONS: &str = "qué|cómo|cuándo|dónde|quién|cuál|cuánto|cuánta|cuántos|cuántas|what|how|when|where|who|\
                             why|which";
/// "Why is it…" asks, and "why it is…" and "what is…" say what to write.
pub const ASKS_AT_ONCE: &str = "how|when|where|why";
/// The first word of what is to be written.
pub const TO_BE_WRITTEN: [&str; 5] = [
    // To whom, about what, where, how and when.
    "a|al|para|por|con|sin|de|del|en|sobre|desde|hasta|segun|entre|acerca|respecto|durante|tras|contra|hacia|to|for|\
     with|without|about|in|into|on|onto|at|from|as|of|like|by|back|down|up|out|over|again|away|ahead|along|around",
    "que|como|cuando|donde|quien|cual|si|porque|mientras|if|because|while",
    "y|e|o|ni|and|or|then",
    "aqui|ahi|alli|arriba|abajo|debajo|encima|dentro|justo|delante|detras|junto|antes|primero|here|there|below|above|\
     right|next|before|after|first",
    // How well and how much, and what stands for something else.
    "bien|mal|mejor|peor|claro|rapido|despacio|lento|deprisa|fatal|regular|mucho|poco|bastante|demasiado|menos|mas|\
     muy|tan|asi|solo|nada|cualquier|cualquiera|lo|bonito|pronto|fenomenal|increible|horrible|precioso|maravilla|tú|\
     él|ella|usted|it|them|him|us|more|less|better|faster|slower|quickly|slowly|clearly|carefully|well|shorter|longer|\
     anything|nothing|whatever|new|really|very|saying|asking|thanking|explaining|apologizing|apologising|confirming|\
     requesting|letting|inviting|reminding",
];
/// What people write: "un correo", "tres ideas", "tests para el login".
pub const WRITINGS: [&str; 5] = [
    "correo|correos|email|emails|e-mail|mail|mails|mensaje|mensajes|sms|whatsapp|nota|notas|carta|cartas|texto|textos|\
     parrafo|parrafos|frase|frases|palabra|palabras|letra|letras|linea|lineas|titulo|titulos|titular|titulares|asunto|\
     respuesta|respuestas|comentario|comentarios|descripcion|descripciones|resumen|resumenes|informe|informes|\
     articulo|articulos|entrada|entradas|post|posts|tuit|tuits|tweet|tweets|hilo|hilos|poema|poemas|poesia|cancion|\
     canciones|cuento|cuentos|historia|historias|novela|novelas|libro|libros|guion|guiones|ensayo|ensayos|discurso|\
     columna|columnas|resena|resenas",
    "codigo|funcion|funciones|clase|clases|test|tests|script|scripts|documentacion|documento|documentos|docs|\
     instrucciones|pregunta|preguntas|idea|ideas|ejemplo|ejemplos|lista|listas|plan|planes|propuesta|propuestas|\
     contrato|contratos|requisitos|objetivos|conclusiones|curriculum|biografia|bio|copy|anuncio|anuncios|eslogan|\
     prompt|prompts|consulta|consultas|formula|formulas|receta|recetas|felicitacion|invitacion|saludo|saludos|\
     despedida|firma|cosa|cosas|tonterias|chorradas",
    "explicacion|explicaciones|introduccion|conclusion|presentacion|disculpas|excusa|excusas|chiste|chistes|broma|\
     bromas|verso|versos|rima|rimas|refran|refranes|dedicatoria|borrador|esquema|indice|traduccion|sugerencias|\
     consejos|razones|alternativas|opciones|hashtags|faqs",
    "nombre|nombres|apellido|apellidos|direccion|direcciones|telefono|telefonos|numero|numeros|fecha|fechas|\
     contrasena|contrasenas|usuario|edad|dato|datos",
    "message|messages|note|notes|letter|letters|text|texts|paragraph|paragraphs|sentence|sentences|word|words|line|\
     lines|title|titles|headline|headlines|subject|reply|replies|answer|answers|response|responses|comment|comments|\
     description|descriptions|summary|summaries|report|reports|article|articles|thread|threads|poem|poems|poetry|song|\
     songs|story|stories|novel|novels|book|books|essay|essays|speech|code|function|functions|documentation|\
     instructions|question|questions|example|examples|list|lists|proposal|proposals|contract|ad|ads|slogan|query|\
     recipe|recipes|invitation|greeting|signature|thing|things|stuff|name|names|surname|address|addresses|phone|\
     number|numbers|date|dates|password|passwords|username|data",
];
/// The text itself may follow one: "el mensaje no voy".
pub const INTRODUCES: &str = "correo|email|e-mail|mail|mensaje|sms|whatsapp|nota|texto|parrafo|frase|palabra|letra|\
                              linea|titulo|titular|asunto|respuesta|comentario|post|tuit|tweet|saludo|despedida|\
                              eslogan|lema|refran|pregunta|cartel|letrero|aviso|etiqueta|message|note|text|paragraph|\
                              sentence|word|line|title|headline|subject|reply|answer|comment|slogan|question|greeting";
/// Where a text goes, who gets it, and in which language.
pub const PLACES: [&str; 3] = [
    "chat|chats|canal|canales|grupo|grupos|equipo|jefe|jefa|cliente|gente|conversacion|campo|campos|buscador|busqueda|\
     barra|terminal|consola|formulario|casilla|celda|pagina|pestana|ventana|cuerpo|archivo|fichero|pantalla|editor|\
     caja|cuadro|recuadro|principio|final|inicio|medio|cabecera|pie|tarjeta|hoja|tabla|calendario|agenda|todos|todas|\
     ella|ellos|ellas|él",
    "channel|channels|group|team|boss|client|everyone|everybody|conversation|field|fields|box|bar|search|console|form|\
     cell|page|tab|window|body|file|screen|beginning|end|top|bottom|header|footer|card|sheet|table|calendar|him|her|\
     them",
    "ingles|espanol|castellano|frances|aleman|italiano|portugues|catalan|gallego|euskera|chino|japones|coreano|arabe|\
     ruso|english|spanish|french|german|italian|portuguese|catalan|chinese|japanese|korean|arabic|russian",
];
pub const TO_OR_IN: &str = "a|al|en|para|como|dentro|to|in|into|on|onto|at|for|as|inside";
/// Between those and the place: "en la primera página", "to the whole team".
pub const OF_A_PLACE: &str = "a|an|el|la|los|las|un|una|este|esta|ese|esa|the|this|that|del|de|primer|primera|ultimo|\
                              ultima|mismo|misma|otro|otra|nuevo|nueva|whole|first|last|same|other|new|todo|toda";
/// English writes these with a capital, too, and they are no place.
pub const NO_PLACE: &str = "i|i'm|i'll|i've|i'd|monday|tuesday|wednesday|thursday|friday|saturday|sunday|january|\
                            february|april|june|july|august|september|october|november|december|christmas|easter";
/// "A su disposición" is no person.
pub const NOBODY: &str = "disposicion|gusto|aire|vez|ritmo|cargo|alcance|disposal|convenience|pace";
/// "A mi hermana", "for my boss".
pub const OF_SOMEBODY: &str = "mi|mis|tu|tus|su|sus|my|your|his|her|our|their";
/// Without a verb before it, it says where the text goes or what it is about:
/// "Madrid en ciudad", "hola para Marta".
pub const BELONGS: &str = "en|para|sobre|acerca|in|into|on|onto|about|for";
/// What there is to do has them, too: "comprar un regalo para Javi".
pub const OF_WHAT_TO_DO: &str = "para|sobre|acerca|about|for";
/// They end as a verb does that says what to do, and are none.
pub const NOT_TO_DO: &str = "ayer|mujer|lugar|hogar|alquiler|taller|azucar|bar|mar|par|car|star|dollar|calendar|sugar|\
                             similar|popular|regular|familiar|movil|air|chair|fair|pair|repair|their";
/// The same, unless a new part begins with it: "que te mejores".
pub const JOINS: &str = "que|como|cuando|si|donde|pero|when|if|where|how|but";
/// No verb follows one at once: "un cartel de se traspasa".
pub const OF: &str = "de|del|a|al|con|en|para|por|sobre|of|for|with|to|about|on|in";
/// After "hola a" and "gracias a" they are the ones who read it.
pub const READERS: &str = "todos|todas|ti|vosotros|vosotras|usted|ustedes|ambos|all|everyone|everybody|you|both";
/// How it should be.
pub const STYLE: &str = "formal|informal|tono|tone|mayuscula|mayusculas|minuscula|minusculas|negrita|cursiva|bold|\
                         italic|italics|caps|uppercase|lowercase|diciendo|diciendole|diciendoles|saying|telling";
/// At its end they are of the order, as in "hola aquí", unless somebody is
/// there: "ya estoy aquí".
pub const THERE: &str = "aqui|ahi|arriba|abajo|debajo|encima|here|below|above";
pub const IS_THERE: &str = "estoy|estamos|estas|está|estan|estare|estaremos|sigo|seguimos|espero|esperamos|vivo|vemos|quedamos|i'm|we're|you're|he's|\
                            she's|they're|is|are";
/// The same, unless something happened again: "ha fallado otra vez".
pub const AGAIN: [&str; 3] = ["again", "otra vez", "de nuevo"];
pub const HAPPENED: &str = "ha|han|he|hemos|está|estan|has|have|is|was|it's|failed|broke|crashed|happened";
pub const TIMES: &str = "veces|times";
/// A mark or a letter by its name.
pub const SPELLED: [&str; 9] = [
    "coma|punto|arroba|guion|interrogacion|exclamacion|comillas|parentesis|asterisco|almohadilla|emoji|emojis|\
     emoticono|tilde|tildes|acento|barra|zeta|hache|uve|corchete|comma|colon|semicolon|period|hyphen|dash|dot|\
     underscore|slash|newline|apostrophe|hashtag|unquote",
    "dos|puntos puntos|suspensivos",
    "efe|jota|ele|elle|eme|ene|erre|equis|eles|enes|erres|emes|eses|haches",
    "be|ce|ge|pe|te|ka de",
    "question|exclamation mark",
    "new line|paragraph",
    "salto de",
    "nueva linea",
    "at sign",
];
/// They think aloud.
pub const HESITATES: &str = "eh|ehm|em|mmm|mm|hmm|um|uh|uhm|erm";
/// Only between two marks: "el, este, viernes", and not "este viernes".
pub const HESITATES_ALONE: &str = "este|ah";
/// Between two marks: "el lunes, no, el martes".
pub const CORRECTS: [&str; 6] = [
    "no|bueno|actually",
    "perdon|perdona|digo|espera|corrijo|rectifico|mentira|miento|sorry|wait|correction",
    "bueno|ay|uy|ah|actually no",
    "no espera|perdon|mejor|bueno|wait|sorry|actually",
    "o mejor",
    "or rather|better",
];
/// Whatever follows.
pub const TAKES_BACK: [&str; 9] = [
    "mejor dicho|pon|escribe|di|dile",
    "quiero|queria decir",
    "borra|olvida|tacha|quita eso|todo",
    "me [he] equivoco|equivocado",
    "olvidalo|dejalo",
    "i mean|meant",
    "scratch|strike|forget|make that",
    "make it",
    "never mind",
];
/// Before "digo" it is no correction: "luego te digo".
pub const BEFORE_DIGO: &str = "te|le|les|os|lo|la|se|no|ya|que|me|yo";
/// What the agent does after the text.
pub const DOES_NEXT: [&str; 4] = [
    "abre|cierra|pulsa|presiona|aprieta|dale|apaga|enciende|minimiza|maximiza|silencia|guarda|guardalo|selecciona|\
     copia|copialo|pega|pegalo|envia|envialo|enviaselo|manda|mandalo|mandaselo|publica|publicalo|escribe|escribeme|\
     teclea|dicta|cierralo|cierrala|abrelo|traducelo|corrigelo|borralo|ponlo|ponle|ponme|hazlo",
    "open|close|press|hit|click|tap|save|send|copy|paste|select|scroll|submit|post|publish|write|type|translate",
    "haz|hazme clic|click|scroll|captura",
    "sal|salte de|del",
];
/// The same, unless the text asks somebody for things anyway: "arregla el bug
/// y haz commit".
pub const MAY_DO_NEXT: &str = "di|dime|dile|diles|avisame|avisa|pon|haz|busca|buscalo|borra|anade|adjunta|llama|leeme|\
                               leelo|lee|contesta|responde|ten|callate|para|termina|sube|baja|cambia|cambialo|ve|vete|\
                               vuelve|marca|acepta|comparte|compartelo|imprime|quita|firma|espera|go|search|delete|\
                               add|attach|reply|call|tell|read|wait|turn|play|put|move|switch|make|share|fix";
/// What an order is about begins with one: "y apaga el ordenador".
pub const A_THING: &str = "el|la|los|las|un|una|esto|eso|mi|tu|este|esta|ese|esa|al|a";
/// "And mute me", "and lock the screen".
pub const A_THING_IN_ENGLISH: &str = "the|this|that|a|my|me|it|them|some|all";
/// They end as an order does, and are none.
pub const NO_ORDER: &str = "sobre|desde|hasta|para|entre|ante|durante|mediante|cada|toda|otra|nuestra|vuestra|esa|\
                            esta|una|era|fuera|cuya|aunque|porque|siempre|adelante|ahora|manana|perdona|disculpa|\
                            excepto|echale|echales|echame|with|for|in|on|at|to|of|from|into|by|as|about|like|and|or|\
                            but|if|when|while|because|than|then|since|during|so|also|not|only|even|after|before|until|\
                            over|all|both|half|there|here|what|where|how|why|which|who|whether|now";
/// Said alone, they do something with what is there.
pub const DOES_IT: &str = "envia|envialo|enviaselo|manda|mandalo|mandaselo|dale|pulsa|presiona|aprieta";
pub const AND: &str = "y|e|and|luego|despues|then|o|ahora|now|mejor|antes|primero|first|tambien|also|pero|but|favor|\
                       please";
pub const NOT_SENT: [&str; 4] = [
    "sin enviar|enviarlo|mandar|mandarlo",
    "no [lo|la] envies|mandes",
    "don't|not send",
    "without sending",
];
/// In a terminal.
pub const COMMANDS: &str = "git|npm|npx|pnpm|yarn|bun|cargo|docker|sudo|brew|pip|python|python3|ssh|curl|kubectl|cd|\
                            ls|mkdir|claude";
/// Nobody ends with one. After the second ones there is not even a comma.
pub const GOES_ON: [&str; 2] = [
    "y|e|o|ni|que|de|a|en|con|para|por|te|nos|os|le|les|se|pero|porque|como|cuando|si|and|or|but|to|of|with|for|\
     because|if",
    "el|la|los|las|un|una|del|al|mi|tu|su|the|an|my|your",
];
/// "Para él", and not "lo vemos él": a speech model writes the article so when
/// nothing comes after it.
pub const BEFORE_HIM: &str = "a|con|contra|de|en|entre|hacia|para|por|segun|sin|sobre|y|o|ni|que|como|es|era|fue|sea|\
                              solo|menos";
/// Said to the agent, or written to somebody?
pub const COURTESIES: [&str; 2] = ["por favor", "porfa|please"];
pub const RIGHT: &str = "vale|ok|okay";
pub const THANKS: [&str; 2] = ["gracias|thanks", "muchas gracias"];
