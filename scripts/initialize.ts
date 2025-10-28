import * as anchor from "@coral-xyz/anchor";
import { PublicKey, SystemProgram } from "@solana/web3.js";
import idl from "../target/idl/solana_survivor.json";
import { Keypair } from "@solana/web3.js";
import fs from "fs";

const PROGRAM_ID = new PublicKey("2VZKC2kK7AJk1iTc748x1e9zTMp4Uje4dYMhwGBL1mZY");

// ✅ ADMIN ADDRESS
const ADMIN_ADDRESS = new PublicKey("C5DRVNoafZwpKAvSeo8RDN1hPzz7egYPyfV8oZiPCzSj");

const keypairPath = "/Users/qtrix/.config/solana/id.json";
const secret = JSON.parse(fs.readFileSync(keypairPath, "utf-8"));
const keypair = Keypair.fromSecretKey(new Uint8Array(secret));

// Helper function to wait
const sleep = (ms: number) => new Promise(resolve => setTimeout(resolve, ms));

async function main() {
    const connection = new anchor.web3.Connection("https://api.devnet.solana.com");
    const wallet = new anchor.Wallet(keypair);
    const provider = new anchor.AnchorProvider(
        connection,
        wallet,
        anchor.AnchorProvider.defaultOptions()
    );
    anchor.setProvider(provider);

    const program = new anchor.Program(idl as any, provider);
    console.log("Program ID:", PROGRAM_ID.toString());
    console.log("Admin Address:", ADMIN_ADDRESS.toString());

    const [gameRegistryPDA] = PublicKey.findProgramAddressSync(
        [Buffer.from("game_registry")],
        PROGRAM_ID
    );

    console.log("Game Registry PDA:", gameRegistryPDA.toString());

    try {
        const registry = await program.account["gameRegistry"].fetch(gameRegistryPDA);
        console.log("\n✅ Registry already initialized!");
        console.log("───────────────────────────────────────");
        console.log("Game count:", registry.gameCount.toString());
        console.log("Total games:", registry.totalGamesCreated.toString());
        console.log("Admin:", registry.admin.toString());

        // Verify admin address
        if (registry.admin.toString() === ADMIN_ADDRESS.toString()) {
            console.log("\n✅ Admin address verified correctly!");
        } else {
            console.log("\n⚠️  Admin address mismatch!");
            console.log("Expected:", ADMIN_ADDRESS.toString());
            console.log("Got:", registry.admin.toString());
        }
    } catch (e) {
        console.log("\n📝 Registry not found, initializing...");

        try {
            // ✅ Initialize WITH admin parameter
            const tx = await program.methods
                .initialize(ADMIN_ADDRESS)
                .accounts({
                    gameRegistry: gameRegistryPDA,
                    authority: provider.wallet.publicKey,
                    systemProgram: SystemProgram.programId,
                })
                .rpc();

            console.log("\n✅ Registry initialized successfully!");
            console.log("Transaction:", tx);
            console.log("Admin set to:", ADMIN_ADDRESS.toString());

            // ✅ Wait for blockchain to process (3 seconds)
            console.log("\n⏳ Waiting for blockchain confirmation...");
            await sleep(3000);

            // Verify initialization with retry logic
            let retries = 3;
            let registry = null;

            for (let i = 0; i < retries; i++) {
                try {
                    registry = await program.account["gameRegistry"].fetch(gameRegistryPDA);
                    break; // Success!
                } catch (fetchError) {
                    if (i < retries - 1) {
                        console.log(`Retry ${i + 1}/${retries}... waiting 2 seconds`);
                        await sleep(2000);
                    } else {
                        throw fetchError;
                    }
                }
            }

            if (registry) {
                console.log("\n📊 Registry Details:");
                console.log("───────────────────────────────────────");
                console.log("Game count:", registry.gameCount.toString());
                console.log("Total games created:", registry.totalGamesCreated.toString());
                console.log("Admin:", registry.admin.toString());

                if (registry.admin.toString() === ADMIN_ADDRESS.toString()) {
                    console.log("\n✅ Admin verified successfully!");
                }
            }
        } catch (initError) {
            console.error("\n❌ Error initializing registry:");
            console.error(initError);
        }
    }
}

main().catch(console.error);