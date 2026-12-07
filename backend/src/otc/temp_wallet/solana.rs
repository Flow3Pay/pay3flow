//! Solana key material and SPL-token transfers built with `solana-sdk` and
//! `spl-token` (spec §5.1.1). No instruction bytes are hand-encoded here.
use super::WalletMaterial;
use crate::otc::error::{invalid, Result};
use solana_sdk::hash::Hash;
use solana_sdk::instruction::{AccountMeta, Instruction};
use solana_sdk::message::Message;
use solana_sdk::pubkey::Pubkey;
use solana_sdk::signer::keypair::keypair_from_seed;
use solana_sdk::transaction::Transaction;
use spl_associated_token_account::solana_program::instruction::Instruction as AtaInstruction;
use spl_associated_token_account::solana_program::pubkey::Pubkey as AtaPubkey;

/// An SPL-token transfer between two token accounts owned by the temp wallet
/// and the payee. Token-account addresses are supplied by the caller because
/// the payer's associated account may not exist yet.
pub(crate) struct SplTransfer {
    pub source_token_account: [u8; 32],
    pub recipient_token_account: [u8; 32],
    /// The temporary wallet that owns the source token account.
    pub owner: [u8; 32],
    /// Owner of the receiving token account, used when it must be created.
    pub recipient_owner: [u8; 32],
    /// The SPL mint moved by this transfer.
    pub mint: [u8; 32],
    /// Prepends an idempotent associated-token-account creation, so a payee or
    /// treasury that has never held the token can still be paid in one step.
    pub create_recipient_account: bool,
    pub amount: u64,
    pub recent_blockhash: [u8; 32],
}

/// The associated token account of `owner` for `mint`.
pub(crate) fn associated_token_address(owner: &[u8; 32], mint: &[u8; 32]) -> [u8; 32] {
    spl_associated_token_account::get_associated_token_address(
        &AtaPubkey::new_from_array(*owner),
        &AtaPubkey::new_from_array(*mint),
    )
    .to_bytes()
}

/// The transaction signature of an already signed envelope, which is the
/// reference the settlement state machine polls for confirmation.
pub(crate) fn signature(signed: &[u8]) -> Result<String> {
    let transaction: Transaction = bincode::deserialize(signed)
        .map_err(|_| invalid("signed Solana transaction could not be read"))?;
    transaction
        .signatures
        .first()
        .map(|signature| signature.to_string())
        .ok_or_else(|| invalid("signed Solana transaction carries no signature"))
}

pub(crate) fn recent_blockhash(signed: &[u8]) -> Result<String> {
    let transaction: Transaction = bincode::deserialize(signed)
        .map_err(|_| invalid("signed Solana transaction could not be read"))?;
    Ok(transaction.message.recent_blockhash.to_string())
}

pub(crate) fn address(public_key: &[u8]) -> Result<String> {
    let bytes: [u8; 32] = public_key
        .try_into()
        .map_err(|_| invalid("Solana public key has the wrong length"))?;
    Ok(Pubkey::new_from_array(bytes).to_string())
}

/// `spl-token` builds the instruction with its own `solana-instruction`
/// version; this maps the already-encoded instruction into the SDK version the
/// message builder consumes. Only the struct fields are copied, never the
/// instruction data.
fn instruction(ix: spl_token::solana_program::instruction::Instruction) -> Instruction {
    Instruction {
        program_id: Pubkey::new_from_array(ix.program_id.to_bytes()),
        accounts: ix
            .accounts
            .into_iter()
            .map(|meta| AccountMeta {
                pubkey: Pubkey::new_from_array(meta.pubkey.to_bytes()),
                is_signer: meta.is_signer,
                is_writable: meta.is_writable,
            })
            .collect(),
        data: ix.data,
    }
}

/// The associated-token-account program is versioned separately from the SDK,
/// so its instruction is mapped the same field-by-field way as `spl-token`'s.
fn ata_instruction(ix: AtaInstruction) -> Instruction {
    Instruction {
        program_id: Pubkey::new_from_array(ix.program_id.to_bytes()),
        accounts: ix
            .accounts
            .into_iter()
            .map(|meta| AccountMeta {
                pubkey: Pubkey::new_from_array(meta.pubkey.to_bytes()),
                is_signer: meta.is_signer,
                is_writable: meta.is_writable,
            })
            .collect(),
        data: ix.data,
    }
}

/// A native SOL transfer between two wallets.
pub(crate) struct SolTransfer {
    pub from: [u8; 32],
    pub to: [u8; 32],
    pub lamports: u64,
    pub recent_blockhash: [u8; 32],
}

impl WalletMaterial {
    pub(crate) fn sign_sol_transfer(&self, transfer: &SolTransfer) -> Result<Vec<u8>> {
        if self.chain() != super::Chain::Solana {
            return Err(invalid("SOL transfers require a Solana temporary wallet"));
        }
        if transfer.lamports == 0 {
            return Err(invalid("SOL transfer amount must be positive"));
        }
        let seed = self.ed25519_secret()?;
        let keypair = keypair_from_seed(seed.as_slice())
            .map_err(|_| invalid("temporary wallet key is invalid"))?;
        let from = Pubkey::new_from_array(transfer.from);
        let to = Pubkey::new_from_array(transfer.to);
        let ix = solana_system_interface::instruction::transfer(&from, &to, transfer.lamports);
        // Map from system-interface instruction to SDK instruction.
        let ix = solana_sdk::instruction::Instruction {
            program_id: solana_sdk::pubkey::Pubkey::new_from_array(ix.program_id.to_bytes()),
            accounts: ix
                .accounts
                .into_iter()
                .map(|meta| solana_sdk::instruction::AccountMeta {
                    pubkey: solana_sdk::pubkey::Pubkey::new_from_array(meta.pubkey.to_bytes()),
                    is_signer: meta.is_signer,
                    is_writable: meta.is_writable,
                })
                .collect(),
            data: ix.data,
        };
        let blockhash = Hash::new_from_array(transfer.recent_blockhash);
        let message = Message::new_with_blockhash(&[ix], Some(&from), &blockhash);
        let mut transaction = Transaction::new_unsigned(message);
        transaction.sign(&[&keypair], blockhash);
        bincode::serialize(&transaction)
            .map_err(|_| invalid("Solana transaction could not be serialized"))
    }

    pub(crate) fn sign_spl_transfer(&self, transfer: &SplTransfer) -> Result<Vec<u8>> {
        if self.chain() != super::Chain::Solana {
            return Err(invalid("SPL transfers require a Solana temporary wallet"));
        }
        if transfer.amount == 0 {
            return Err(invalid("SPL transfer amount must be positive"));
        }
        let seed = self.ed25519_secret()?;
        let keypair = keypair_from_seed(seed.as_slice())
            .map_err(|_| invalid("temporary wallet key is invalid"))?;
        let source = Pubkey::new_from_array(transfer.source_token_account);
        let destination = Pubkey::new_from_array(transfer.recipient_token_account);
        let owner = Pubkey::new_from_array(transfer.owner);
        let mut instructions = Vec::new();
        if transfer.create_recipient_account {
            let account = spl_associated_token_account::instruction::create_associated_token_account_idempotent(
                &AtaPubkey::new_from_array(transfer.owner),
                &AtaPubkey::new_from_array(transfer.recipient_owner),
                &AtaPubkey::new_from_array(transfer.mint),
                &AtaPubkey::new_from_array(spl_token::id().to_bytes()),
            );
            instructions.push(ata_instruction(account));
        }
        let built = spl_token::instruction::transfer(
            &spl_token::id(),
            &source,
            &destination,
            &owner,
            &[],
            transfer.amount,
        )
        .map_err(|_| invalid("SPL transfer instruction could not be built"))?;
        instructions.push(instruction(built));
        let blockhash = Hash::new_from_array(transfer.recent_blockhash);
        let message = Message::new_with_blockhash(&instructions, Some(&owner), &blockhash);
        let mut transaction = Transaction::new_unsigned(message);
        transaction.sign(&[&keypair], blockhash);
        bincode::serialize(&transaction)
            .map_err(|_| invalid("Solana transaction could not be serialized"))
    }
}

#[cfg(test)]
mod tests {
    use super::super::Chain;
    use super::*;

    fn material() -> WalletMaterial {
        WalletMaterial::from_seed(Chain::Solana, &[7u8; 32], 0, false).expect("material")
    }

    #[test]
    fn native_gas_transfer_has_a_stable_reference_before_broadcast() {
        let material = material();
        let owner: [u8; 32] = material.public_key().unwrap().try_into().unwrap();
        let transfer = SolTransfer {
            from: owner,
            to: [9u8; 32],
            lamports: 500_000,
            recent_blockhash: [5u8; 32],
        };
        let signed = material.sign_sol_transfer(&transfer).unwrap();
        let transaction: Transaction = bincode::deserialize(&signed).unwrap();
        assert_eq!(transaction.message.instructions.len(), 1);
        assert_eq!(transaction.message.account_keys[0].to_bytes(), owner);
        assert!(transaction.signatures[0].verify(
            transaction.message.account_keys[0].as_ref(),
            &transaction.message_data(),
        ));
        let reference = signature(&signed).unwrap();
        assert_eq!(
            recent_blockhash(&signed).unwrap(),
            Hash::new_from_array([5u8; 32]).to_string()
        );
        assert_eq!(
            reference,
            signature(&material.sign_sol_transfer(&transfer).unwrap()).unwrap()
        );
    }

    #[test]
    fn spl_transfer_is_built_and_signed_by_the_sdk() {
        let material = material();
        let owner: [u8; 32] = material.public_key().unwrap().try_into().unwrap();
        let bytes = material
            .sign_spl_transfer(&SplTransfer {
                source_token_account: [3u8; 32],
                recipient_token_account: [4u8; 32],
                owner,
                recipient_owner: [9u8; 32],
                mint: [8u8; 32],
                create_recipient_account: false,
                amount: 29_000_000,
                recent_blockhash: [5u8; 32],
            })
            .unwrap();
        let transaction: Transaction = bincode::deserialize(&bytes).unwrap();
        assert_eq!(transaction.signatures.len(), 1);
        assert_eq!(transaction.message.instructions.len(), 1);
        assert_eq!(transaction.message.account_keys[0].to_bytes(), owner);
        assert!(transaction.signatures[0].verify(
            transaction.message.account_keys[0].as_ref(),
            &transaction.message_data(),
        ));
    }

    #[test]
    fn missing_recipient_account_is_created_idempotently_in_the_same_transaction() {
        let material = material();
        let owner: [u8; 32] = material.public_key().unwrap().try_into().unwrap();
        let mint = [8u8; 32];
        let payee = [9u8; 32];
        let bytes = material
            .sign_spl_transfer(&SplTransfer {
                source_token_account: associated_token_address(&owner, &mint),
                recipient_token_account: associated_token_address(&payee, &mint),
                owner,
                recipient_owner: payee,
                mint,
                create_recipient_account: true,
                amount: 29_000_000,
                recent_blockhash: [5u8; 32],
            })
            .unwrap();
        let transaction: Transaction = bincode::deserialize(&bytes).unwrap();
        assert_eq!(transaction.message.instructions.len(), 2);
        assert_eq!(
            transaction.message.account_keys
                [transaction.message.instructions[0].program_id_index as usize]
                .to_bytes(),
            Pubkey::new_from_array(spl_associated_token_account::id().to_bytes()).to_bytes(),
        );
        assert!(signature(&bytes).is_ok());
    }
}
