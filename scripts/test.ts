import * as anchor from "@project-serum/anchor";
import { Program, BN } from "@project-serum/anchor";
import { SolanaSurvivor } from "../target/types/solana_survivor";
import { LAMPORTS_PER_SOL } from "@solana/web3.js";

async function main() {
    // Setup
    anchor.setProvider(anchor.AnchorProvider.env());
    const program = anchor.workspace.SolanaSurvivor as Program<SolanaSurvivor>;
    const provider = program.provider;

    // PDA-uri
    const [gameRegistryPDA] = await anchor.web3.PublicKey.findProgramAddress(
        [Buffer.from("game_registry")],
        program.programId
    );

    console.log("🎮 Testing Solana Survivor Contract");
    console.log("=====================================\n");

    // 1. CREEAZĂ UN JOC DE TEST
    console.log("1️⃣ Creating a test game...");

    try {
        // Obține game count pentru a calcula următorul game PDA
        const registry = await program.account.gameRegistry.fetch(gameRegistryPDA);
        const gameId = registry.gameCount;

        const [gamePDA] = await anchor.web3.PublicKey.findProgramAddress(
            [Buffer.from("game"), gameId.toArrayLike(Buffer, 'le', 8)],
            program.programId
        );

        // Parametrii jocului
        const entryFee = new BN(0.5 * LAMPORTS_PER_SOL); // 0.5 SOL
        const maxPlayers = 10;
        const startTime = new BN(Math.floor(Date.now() / 1000) + 3600); // +1 oră

        // Creează jocul
        const createTx = await program.methods
            .createGame(entryFee, maxPlayers, startTime)
            .accounts({
                game: gamePDA,
                gameRegistry: gameRegistryPDA,
                creator: provider.publicKey,
                systemProgram: anchor.web3.SystemProgram.programId,
            })
            .rpc();

        console.log("✅ Game created!");
        console.log("   Transaction:", createTx);
        console.log("   Game PDA:", gamePDA.toBase58());
        console.log("   Entry fee:", entryFee.toNumber() / LAMPORTS_PER_SOL, "SOL");
        console.log("   Max players:", maxPlayers);

        // Citește datele jocului
        const gameData = await program.account.game.fetch(gamePDA);
        console.log("\n📊 Game Data:");
        console.log("   Game ID:", gameData.gameId.toString());
        console.log("   Creator:", gameData.creator.toBase58());
        console.log("   Status:", Object.keys(gameData.status)[0]);
        console.log("   Current players:", gameData.currentPlayers);
        console.log("   Prize pool:", gameData.prizePool.toNumber() / LAMPORTS_PER_SOL, "SOL");

        // 2. INTRĂ ÎN JOC (cu alt wallet pentru test)
        console.log("\n2️⃣ Entering the game with a test wallet...");

        // Creează un wallet de test
        const testWallet = anchor.web3.Keypair.generate();

        // Finanțează wallet-ul de test
        const airdropTx = await provider.connection.requestAirdrop(
            testWallet.publicKey,
            2 * LAMPORTS_PER_SOL
        );
        await provider.connection.confirmTransaction(airdropTx);
        console.log("   Test wallet funded with 2 SOL");

        // Intră în joc cu wallet-ul de test
        const enterTx = await program.methods
            .enterGame()
            .accounts({
                game: gamePDA,
                player: testWallet.publicKey,
                systemProgram: anchor.web3.SystemProgram.programId,
            })
            .signers([testWallet])
            .rpc();

        console.log("✅ Player joined the game!");
        console.log("   Transaction:", enterTx);
        console.log("   Player:", testWallet.publicKey.toBase58());

        // Verifică datele actualizate
        const updatedGame = await program.account.game.fetch(gamePDA);
        console.log("\n📊 Updated Game Data:");
        console.log("   Current players:", updatedGame.currentPlayers);
        console.log("   Prize pool:", updatedGame.prizePool.toNumber() / LAMPORTS_PER_SOL, "SOL");
        console.log("   Players list:", updatedGame.players.map(p => p.toBase58()));

        // 3. LISTEAZĂ TOATE JOCURILE
        console.log("\n3️⃣ Fetching all games...");

        const allGames = await program.account.game.all();
        console.log(`\n📋 Found ${allGames.length} games total:`);

        allGames.forEach((gameAccount, index) => {
            const game = gameAccount.account;
            console.log(`\n   Game #${game.gameId.toString()}:`);
            console.log(`   - Status: ${Object.keys(game.status)[0]}`);
            console.log(`   - Players: ${game.currentPlayers}/${game.maxPlayers}`);
            console.log(`   - Entry fee: ${game.entryFee.toNumber() / LAMPORTS_PER_SOL} SOL`);
            console.log(`   - Prize pool: ${game.prizePool.toNumber() / LAMPORTS_PER_SOL} SOL`);
            console.log(`   - Start time: ${new Date(game.startTime.toNumber() * 1000).toLocaleString()}`);
        });

        // 4. TESTEAZĂ VALIDĂRILE
        console.log("\n4️⃣ Testing validations...");

        // Test: Încearcă să intri în același joc de două ori
        try {
            await program.methods
                .enterGame()
                .accounts({
                    game: gamePDA,
                    player: testWallet.publicKey,
                    systemProgram: anchor.web3.SystemProgram.programId,
                })
                .signers([testWallet])
                .rpc();
            console.log("❌ Should have failed - player already in game");
        } catch (error) {
            console.log("✅ Correctly rejected duplicate entry:", error.message);
        }

        // Test: Încearcă să creezi un joc cu entry fee prea mic
        try {
            const newGameId = (await program.account.gameRegistry.fetch(gameRegistryPDA)).gameCount;
            const [newGamePDA] = await anchor.web3.PublicKey.findProgramAddress(
                [Buffer.from("game"), newGameId.toArrayLike(Buffer, 'le', 8)],
                program.programId
            );

            await program.methods
                .createGame(
                    new BN(0.01 * LAMPORTS_PER_SOL), // 0.01 SOL (prea puțin)
                    5,
                    new BN(Math.floor(Date.now() / 1000) + 3600)
                )
                .accounts({
                    game: newGamePDA,
                    gameRegistry: gameRegistryPDA,
                    creator: provider.publicKey,
                    systemProgram: anchor.web3.SystemProgram.programId,
                })
                .rpc();
            console.log("❌ Should have failed - entry fee too low");
        } catch (error) {
            console.log("✅ Correctly rejected low entry fee:", error.message);
        }

        console.log("\n✨ All tests completed successfully!");

    } catch (error) {
        console.error("❌ Error during testing:", error);
    }
}

main().then(
    () => process.exit(0),
    (error) => {
        console.error(error);
        process.exit(1);
    }
);