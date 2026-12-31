//! Schema types of generic parameters and map keys, for the declarations of generic schemas.

use std::collections::HashSet;

use specta::{
    Types,
    datatype::{DataType, Fields, NamedReferenceType, Primitive, Reference},
};

use crate::{
    Effect, Error, opaque,
    primitives::{
        Generics, escape_string_literal, key_generics_for, map_key_generic_name,
        named_reference_ty, referenced_schema_name, rendered_reference_generics, sanitise_key,
    },
};

pub(crate) fn collect_generic_names(dt: &DataType, result: &mut HashSet<String>) {
    match dt {
        DataType::Generic(generic) => {
            result.insert(generic.name().to_string());
        }
        DataType::List(list) => collect_generic_names(&list.ty, result),
        DataType::Map(map) => {
            collect_generic_names(map.key_ty(), result);
            collect_generic_names(map.value_ty(), result);
        }
        DataType::Nullable(inner) => collect_generic_names(inner, result),
        DataType::Struct(strct) => match &strct.fields {
            Fields::Unit => {}
            Fields::Unnamed(fields) => {
                for field in fields.fields.iter().filter_map(|field| field.ty.as_ref()) {
                    collect_generic_names(field, result);
                }
            }
            Fields::Named(fields) => {
                for (_, field) in &fields.fields {
                    if let Some(ty) = &field.ty {
                        collect_generic_names(ty, result);
                    }
                }
            }
        },
        DataType::Enum(enm) => {
            for (_, variant) in &enm.variants {
                match &variant.fields {
                    Fields::Unit => {}
                    Fields::Unnamed(fields) => {
                        for field in fields.fields.iter().filter_map(|field| field.ty.as_ref()) {
                            collect_generic_names(field, result);
                        }
                    }
                    Fields::Named(fields) => {
                        for (_, field) in &fields.fields {
                            if let Some(ty) = &field.ty {
                                collect_generic_names(ty, result);
                            }
                        }
                    }
                }
            }
        }
        DataType::Tuple(tuple) => {
            for element in &tuple.elements {
                collect_generic_names(element, result);
            }
        }
        DataType::Intersection(parts) => {
            for part in parts {
                collect_generic_names(part, result);
            }
        }
        DataType::Reference(Reference::Named(reference)) => match &reference.inner {
            NamedReferenceType::Inline { dt, .. } => collect_generic_names(dt, result),
            NamedReferenceType::Reference { generics, .. } => {
                for (_, ty) in generics {
                    collect_generic_names(ty, result);
                }
            }
            NamedReferenceType::Recursive(_) => {}
        },
        DataType::Primitive(_) | DataType::Reference(Reference::Opaque(_)) => {}
    }
}

pub(crate) fn generic_map_key_parameters(dt: &DataType, types: &Types) -> HashSet<String> {
    fn collect_fields(
        fields: &Fields,
        types: &Types,
        in_key: bool,
        generics: &Generics,
        visiting: &mut HashSet<Reference>,
        result: &mut HashSet<String>,
    ) {
        match fields {
            Fields::Unit => {}
            Fields::Unnamed(fields) => {
                for field in fields.fields.iter().filter_map(|field| field.ty.as_ref()) {
                    collect(field, types, in_key, generics, visiting, result);
                }
            }
            Fields::Named(fields) => {
                for (_, field) in &fields.fields {
                    if let Some(ty) = &field.ty {
                        collect(ty, types, in_key, generics, visiting, result);
                    }
                }
            }
        }
    }

    fn collect(
        dt: &DataType,
        types: &Types,
        in_key: bool,
        generics: &Generics,
        visiting: &mut HashSet<Reference>,
        result: &mut HashSet<String>,
    ) {
        match dt {
            DataType::Generic(generic) => {
                if let Some((_, replacement)) = generics
                    .iter()
                    .find(|(candidate, _)| candidate == generic)
                    .filter(|(_, ty)| !matches!(ty, DataType::Generic(candidate) if candidate == generic))
                {
                    collect(replacement, types, in_key, generics, visiting, result);
                } else if in_key {
                    result.insert(generic.name().to_string());
                }
            }
            DataType::List(list) => collect(&list.ty, types, in_key, generics, visiting, result),
            DataType::Map(map) => {
                collect(map.key_ty(), types, true, generics, visiting, result);
                collect(map.value_ty(), types, false, generics, visiting, result);
            }
            DataType::Nullable(inner) => collect(inner, types, in_key, generics, visiting, result),
            DataType::Struct(strct) => {
                collect_fields(&strct.fields, types, in_key, generics, visiting, result)
            }
            DataType::Enum(enm) => {
                for (_, variant) in &enm.variants {
                    collect_fields(&variant.fields, types, in_key, generics, visiting, result);
                }
            }
            DataType::Tuple(tuple) => {
                for element in &tuple.elements {
                    collect(element, types, in_key, generics, visiting, result);
                }
            }
            DataType::Intersection(parts) => {
                for part in parts {
                    collect(part, types, in_key, generics, visiting, result);
                }
            }
            DataType::Reference(Reference::Named(reference)) => {
                let key = Reference::Named(reference.clone());
                if !visiting.insert(key.clone()) {
                    return;
                }
                let result = (|| {
                    let ty = named_reference_ty(types, reference, &[]).ok()?;
                    let reference_generics =
                        rendered_reference_generics(reference, generics, types).ok()?;
                    collect(ty, types, in_key, &reference_generics, visiting, result);
                    Some(())
                })();
                visiting.remove(&key);
                let _ = result;
            }
            DataType::Primitive(_) | DataType::Reference(Reference::Opaque(_)) => {}
        }
    }

    let mut result = HashSet::new();
    collect(dt, types, false, &[], &mut HashSet::new(), &mut result);
    result
}

pub(crate) fn map_key_schema_type(
    dt: &DataType,
    types: &Types,
    generics: &Generics,
) -> Result<String, Error> {
    match dt {
        DataType::Primitive(Primitive::str | Primitive::char | Primitive::bool) => {
            Ok("typeof Schema.String".to_string())
        }
        DataType::Primitive(
            Primitive::i8
            | Primitive::i16
            | Primitive::i32
            | Primitive::u8
            | Primitive::u16
            | Primitive::u32,
        ) => Ok("typeof Schema.Int".to_string()),
        DataType::Primitive(Primitive::f16 | Primitive::f32 | Primitive::f64) => {
            Ok("typeof Schema.Finite".to_string())
        }
        DataType::Primitive(_) => Err(Error::bigint_forbidden("generic default key".to_string())),
        DataType::Struct(strct) => {
            let Fields::Unnamed(fields) = &strct.fields else {
                return Ok("Schema.Record.Key".to_string());
            };
            let mut fields = fields.fields.iter().filter_map(|field| field.ty.as_ref());
            let Some(inner) = fields.next() else {
                return Ok("Schema.Record.Key".to_string());
            };
            if fields.next().is_some() {
                return Ok("Schema.Record.Key".to_string());
            }
            map_key_schema_type(inner, types, generics)
        }
        DataType::Enum(_) => Ok("typeof Schema.String".to_string()),
        DataType::Reference(Reference::Named(reference)) => {
            let ty = named_reference_ty(types, reference, &[])?;
            let reference_generics = rendered_reference_generics(reference, generics, types)?;
            map_key_schema_type(ty, types, &reference_generics)
        }
        DataType::Generic(generic) => {
            if let Some((_, replacement)) = generics
                .iter()
                .find(|(candidate, _)| candidate == generic)
                .filter(
                    |(_, ty)| !matches!(ty, DataType::Generic(candidate) if candidate == generic),
                )
            {
                map_key_schema_type(replacement, types, generics)
            } else {
                Ok(map_key_generic_name(generic.name()))
            }
        }
        _ => Ok("Schema.Record.Key".to_string()),
    }
}

pub(crate) fn schema_type(
    dt: &DataType,
    exporter: &Effect,
    types: &Types,
    generics: &Generics,
) -> Result<String, Error> {
    match dt {
        DataType::Primitive(primitive) => Ok(match primitive {
            Primitive::i8
            | Primitive::i16
            | Primitive::i32
            | Primitive::u8
            | Primitive::u16
            | Primitive::u32 => "typeof Schema.Int".to_string(),
            Primitive::f16 | Primitive::f32 | Primitive::f64 => {
                "Schema.NullOr<typeof Schema.Finite>".to_string()
            }
            Primitive::bool => "typeof Schema.Boolean".to_string(),
            Primitive::str | Primitive::char => "typeof Schema.String".to_string(),
            Primitive::usize
            | Primitive::isize
            | Primitive::i64
            | Primitive::u64
            | Primitive::i128
            | Primitive::u128
            | Primitive::f128 => {
                return Err(Error::bigint_forbidden("generic default".to_string()));
            }
        }),
        DataType::Generic(generic) => Ok(generic.name().to_string()),
        DataType::List(list) => Ok(format!(
            "Schema.$Array<{}>",
            schema_type(&list.ty, exporter, types, generics)?
        )),
        DataType::Map(map) => Ok(format!(
            "Schema.$Record<Schema.Record.Key, {}>",
            schema_type(map.value_ty(), exporter, types, generics)?
        )),
        DataType::Nullable(inner) => Ok(format!(
            "Schema.NullOr<{}>",
            schema_type(inner, exporter, types, generics)?
        )),
        DataType::Tuple(tuple) => {
            let elements = tuple
                .elements
                .iter()
                .map(|element| schema_type(element, exporter, types, generics))
                .collect::<Result<Vec<_>, _>>()?
                .join(", ");
            Ok(format!("Schema.Tuple<[{elements}]>"))
        }
        DataType::Struct(strct) => match &strct.fields {
            Fields::Unit => Ok("typeof Schema.Null".to_string()),
            Fields::Unnamed(fields) => {
                let mut field_types = fields.fields.iter().filter_map(|field| field.ty.as_ref());
                let Some(inner) = field_types.next() else {
                    return Ok("Schema.Tuple<[]>".to_string());
                };
                if field_types.next().is_none() {
                    Ok(schema_type(inner, exporter, types, generics)?)
                } else {
                    Ok("Schema.Constraint".to_string())
                }
            }
            Fields::Named(named) => {
                let fields = named
                    .fields
                    .iter()
                    .filter_map(|(name, field)| field.ty.as_ref().map(|ty| (name, field, ty)))
                    .map(|(name, field, ty)| {
                        let ty = schema_type(ty, exporter, types, generics)?;
                        Ok(if field.optional {
                            format!("{}: Schema.optionalKey<{ty}>", sanitise_key(name))
                        } else {
                            format!("{}: {ty}", sanitise_key(name))
                        })
                    })
                    .collect::<Result<Vec<_>, Error>>()?
                    .join("; ");
                Ok(format!("Schema.Struct<{{{fields}}}>"))
            }
        },
        DataType::Enum(enm) => {
            let variants = enm
                .variants
                .iter()
                .filter(|(_, variant)| !variant.skip)
                .map(|(name, variant)| match &variant.fields {
                    Fields::Unit => Ok(format!(
                        "Schema.Literal<\"{}\">",
                        escape_string_literal(name)
                    )),
                    Fields::Named(named) => {
                        let fields = named
                            .fields
                            .iter()
                            .filter_map(|(name, field)| field.ty.as_ref().map(|ty| (name, ty)))
                            .map(|(name, ty)| {
                                Ok(format!(
                                    "{}: {}",
                                    sanitise_key(name),
                                    schema_type(ty, exporter, types, generics)?
                                ))
                            })
                            .collect::<Result<Vec<_>, Error>>()?
                            .join("; ");
                        Ok(format!("Schema.Struct<{{{fields}}}>"))
                    }
                    Fields::Unnamed(fields) => {
                        let elements = fields
                            .fields
                            .iter()
                            .filter_map(|field| field.ty.as_ref())
                            .map(|ty| schema_type(ty, exporter, types, generics))
                            .collect::<Result<Vec<_>, _>>()?;
                        if elements.len() == 1 {
                            Ok(elements[0].clone())
                        } else {
                            Ok(format!("Schema.Tuple<[{}]>", elements.join(", ")))
                        }
                    }
                })
                .collect::<Result<Vec<_>, Error>>()?;
            if variants.is_empty() {
                Ok("typeof Schema.Never".to_string())
            } else if variants.len() == 1 {
                Ok(variants[0].clone())
            } else {
                Ok(format!("Schema.Union<[{}]>", variants.join(", ")))
            }
        }
        DataType::Intersection(_) => Ok("Schema.Constraint".to_string()),
        DataType::Reference(Reference::Named(reference)) => {
            if let NamedReferenceType::Inline { dt, .. } = &reference.inner {
                return schema_type(dt, exporter, types, generics);
            }
            let ndt = types
                .get(reference)
                .ok_or_else(|| Error::dangling_named_reference(format!("{reference:?}")))?;
            let name = referenced_schema_name(exporter, ndt);
            if ndt.generics.is_empty() {
                return Ok(format!("typeof {name}"));
            }
            let reference_generics = rendered_reference_generics(reference, generics, types)?;
            let key_generics = key_generics_for(ndt, types);
            let mut arguments = Vec::new();
            for (generic, ty) in &reference_generics {
                arguments.push(schema_type(ty, exporter, types, generics)?);
                if key_generics.contains(generic.name().as_ref()) {
                    arguments.push(map_key_schema_type(ty, types, generics)?);
                }
            }
            Ok(format!(
                "ReturnType<typeof {name}<{}>>",
                arguments.join(", ")
            ))
        }
        DataType::Reference(Reference::Opaque(reference)) => {
            if reference.downcast_ref::<opaque::Any>().is_some() {
                Ok("typeof Schema.Any".to_string())
            } else if reference.downcast_ref::<opaque::Unknown>().is_some() {
                Ok("typeof Schema.Unknown".to_string())
            } else if reference.downcast_ref::<opaque::Never>().is_some() {
                Ok("typeof Schema.Never".to_string())
            } else if reference.downcast_ref::<opaque::Number>().is_some() {
                Ok("typeof Schema.Number".to_string())
            } else if reference.downcast_ref::<opaque::BigInt>().is_some() {
                Ok("typeof Schema.BigInt".to_string())
            } else {
                Ok("Schema.Constraint".to_string())
            }
        }
    }
}
