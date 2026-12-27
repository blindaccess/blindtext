//! Wire errors. All are copyable and have no dynamic text: failing allocates no memory.

use thiserror::Error;

/// Everything that can go wrong when reading or writing D-Bus.
#[derive(Clone, Copy, Debug, Error, PartialEq, Eq)]
pub enum ErrorCable {
    #[error("firma de {length} bytes, el tope es 255")]
    SignatureTooMuchLong { length: usize },
    #[error("código de tipo inválido en la firma: {source_code}")]
    CodeTypeInvalid { source_code: u8 },
    #[error("firma incompleta: falta el elemento de una lista o un cierre")]
    SignatureIncomplete,
    #[error("cierre sin apertura en la firma: {source_code}")]
    ShutdownUnexpected { source_code: u8 },
    #[error("estructura vacía en la firma")]
    StructureEmpties,
    #[error("entrada de diccionario fuera de una lista")]
    InputOutsideOfList,
    #[error("la entrada de diccionario no tiene exactamente dos tipos")]
    InputWithFieldsInvalid,
    #[error("la clave del diccionario no es un tipo básico")]
    KeyNoBasic,
    #[error("más de 32 listas anidadas")]
    DepthListsExceeded,
    #[error("más de 32 estructuras anidadas")]
    DepthStructuresExceeded,
    #[error("más de 64 contenedores anidados")]
    DepthTotalExceeded,
    #[error("se esperaba un solo tipo completo y la firma tiene {quantity}")]
    SignatureNoUnitary { quantity: usize },
    #[error("lectura fuera de rango: {request} bytes en la posición {item_position}")]
    OutsideOfRange {
        item_position: usize,
        request: usize,
    },
    #[error("marca de orden de bytes inválida: {mark}")]
    MarkOrderInvalidates { mark: u8 },
    #[error("booleano inválido: {input_value}")]
    BooleanInvalid { input_value: u32 },
    #[error("relleno con basura en la posición {item_position}")]
    PaddingNoNull { item_position: usize },
    #[error("búfer de salida insuficiente: hacen falta {necessary} bytes y hay {available_item}")]
    BufferInsufficient {
        necessary: usize,
        available_item: usize,
    },
    #[error("texto sin nul final en la posición {item_position}")]
    StringWithoutNul { item_position: usize },
    #[error("texto con utf-8 inválido desde el byte {valid_until}")]
    Utf8Invalid { valid_until: usize },
    #[error("texto con un nul adentro")]
    NulInString,
    #[error("ruta de objeto inválida")]
    PathInvalidates,
    #[error("lista de {length} bytes, el tope es 67108864")]
    ListTooMuchLong { length: usize },
    #[error("se esperaba un valor de tipo {anticipated} y la firma dice {source_code}")]
    TypeUnexpected { anticipated: u8, source_code: u8 },
    #[error("sobran {remaining_excess} bytes después del último valor del cuerpo")]
    DataLeftovers { remaining_excess: usize },
    #[error("mensaje incompleto: hacen falta {necessary} bytes y hay {available_item}")]
    MessageIncomplete {
        necessary: usize,
        available_item: usize,
    },
    #[error("mensaje de {length} bytes, el tope es 134217728")]
    MessageTooMuchLong { length: usize },
    #[error("versión de protocolo {version}, solo se habla la 1")]
    VersionInvalidates { version: u8 },
    #[error("tipo de mensaje inválido")]
    TypeMessageInvalid,
    #[error("serial en cero")]
    SerialZero,
    #[error("serial de respuesta en cero")]
    SerialResponseZero,
    #[error("campo de encabezado con código cero")]
    FieldInvalid,
    #[error("campo de encabezado repetido: {source_code}")]
    FieldRepeated { source_code: u8 },
    #[error("el campo de encabezado {source_code} tiene el tipo {value_type}")]
    FieldWithTypeInvalid { source_code: u8, value_type: u8 },
    #[error("falta el campo de encabezado {source_code}")]
    FieldMissing { source_code: u8 },
    #[error("cuerpo de {length} bytes con firma vacía")]
    BodyWithoutSignature { length: usize },
    #[error("descriptor index {index} exceeds the declared set of {descriptors}")]
    InvalidDescriptorIndex { index: u32, descriptors: u32 },
    #[error("nombre de interfaz inválido")]
    InterfaceInvalidates,
    #[error("nombre de miembro inválido")]
    MemberInvalid,
    #[error("nombre de error inválido")]
    NameErrorInvalid,
    #[error("nombre de bus inválido")]
    NameBusInvalid,
    #[error("quedó un contenedor sin cerrar al terminar el mensaje")]
    ContainerWithoutClose,
}
