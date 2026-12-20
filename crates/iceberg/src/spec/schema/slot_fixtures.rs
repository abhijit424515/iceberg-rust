// Licensed to the Apache Software Foundation (ASF) under one
// or more contributor license agreements.  See the NOTICE file
// distributed with this work for additional information
// regarding copyright ownership.  The ASF licenses this file
// to you under the Apache License, Version 2.0 (the
// "License"); you may not use this file except in compliance
// with the License.  You may obtain a copy of the License at
//
//   http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing,
// software distributed under the License is distributed on an
// "AS IS" BASIS, WITHOUT WARRANTIES OR CONDITIONS OF ANY
// KIND, either express or implied.  See the License for the
// specific language governing permissions and limitations
// under the License.

use strum::IntoEnumIterator;

use crate::spec::datatypes::FieldSlot;
use crate::spec::{
    ListType, MapType, NestedField, NestedFieldRef, PrimitiveType, Schema, StructType, Type,
};

pub(crate) const FIRST_FIELD_ID: i32 = 100;

pub(crate) fn slot_paths(max_depth: usize) -> Vec<Vec<FieldSlot>> {
    let mut paths = vec![vec![FieldSlot::StructField]];
    let mut frontier = paths.clone();
    for _ in 1..max_depth {
        frontier = frontier
            .iter()
            .flat_map(|path| FieldSlot::iter().map(move |slot| [path.as_slice(), &[slot]].concat()))
            .collect();
        paths.extend(frontier.iter().cloned());
    }
    paths
}

#[derive(Debug, Clone)]
pub(crate) struct PathField {
    pub(crate) slot: FieldSlot,
    pub(crate) id: i32,
    pub(crate) name: String,
}

#[derive(Debug, Clone)]
pub(crate) struct SlotSchema {
    pub(crate) schema: Schema,
    pub(crate) path: Vec<PathField>,
}

impl SlotSchema {
    pub(crate) fn leaf(&self) -> &PathField {
        self.path.last().unwrap()
    }

    pub(crate) fn column(&self) -> &NestedFieldRef {
        &self.schema.as_struct().fields()[0]
    }
}

pub(crate) fn schema_with_leaf(path: &[FieldSlot], leaf: Type, leaf_required: bool) -> SlotSchema {
    assert_eq!(path.first(), Some(&FieldSlot::StructField));
    let mut last_id = FIRST_FIELD_ID;
    let mut next_id = || {
        last_id += 1;
        last_id
    };

    let mut child_type = leaf;
    let mut child_required = leaf_required;
    for depth in (1..path.len()).rev() {
        child_type = container(path[depth], child_type, child_required, depth, &mut next_id);
        child_required = false;
    }
    let column = NestedField::new(next_id(), "f0", child_type, child_required);
    let schema = Schema::builder()
        .with_schema_id(0)
        .with_fields([column.into()])
        .build()
        .unwrap();
    let path = fields_along(&schema, path).unwrap();
    SlotSchema { schema, path }
}

pub(crate) fn fields_along(schema: &Schema, slots: &[FieldSlot]) -> Option<Vec<PathField>> {
    fields_along_type(&Type::Struct(schema.as_struct().clone()), slots, None)
}

pub(crate) fn fields_along_type(
    root: &Type,
    slots: &[FieldSlot],
    prefix: Option<&str>,
) -> Option<Vec<PathField>> {
    let mut current = root.clone();
    let mut prefix = prefix.map(str::to_string);
    let mut fields = Vec::with_capacity(slots.len());
    for slot in slots {
        let child = current
            .child_fields()
            .into_iter()
            .find(|(child_slot, _)| child_slot == slot)?
            .1
            .clone();
        let name = match prefix {
            Some(prefix) => format!("{prefix}.{}", child.name),
            None => child.name.clone(),
        };
        fields.push(PathField {
            slot: *slot,
            id: child.id,
            name: name.clone(),
        });
        prefix = Some(name);
        current = (*child.field_type).clone();
    }
    Some(fields)
}

pub(crate) fn all_field_ids(r#type: &Type) -> Vec<i32> {
    r#type
        .child_fields()
        .into_iter()
        .flat_map(|(_, child)| std::iter::once(child.id).chain(all_field_ids(&child.field_type)))
        .collect()
}

fn container(
    slot: FieldSlot,
    child_type: Type,
    child_required: bool,
    depth: usize,
    next_id: &mut impl FnMut() -> i32,
) -> Type {
    let string = || Type::Primitive(PrimitiveType::String);
    match slot {
        FieldSlot::StructField => Type::Struct(StructType::new(vec![
            NestedField::new(next_id(), format!("f{depth}"), child_type, child_required).into(),
        ])),
        FieldSlot::ListElement => Type::List(ListType {
            element_field: NestedField::list_element(next_id(), child_type, child_required).into(),
        }),
        FieldSlot::MapKey => Type::Map(MapType {
            key_field: NestedField::map_key_element(next_id(), child_type).into(),
            value_field: NestedField::map_value_element(next_id(), string(), false).into(),
        }),
        FieldSlot::MapValue => Type::Map(MapType {
            key_field: NestedField::map_key_element(next_id(), string()).into(),
            value_field: NestedField::map_value_element(next_id(), child_type, child_required)
                .into(),
        }),
    }
}
